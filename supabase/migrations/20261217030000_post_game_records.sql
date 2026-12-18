-- A public program name is assigned by the project owner to one dedicated
-- signed-in account. Program name and level strings never establish identity.
create table game.programs (
  id text primary key check (id ~ '^[a-z][a-z0-9_-]{0,47}$'),
  account_id text not null unique references public.accounts(public_id) on delete cascade
);
-- No record data or credentials in the audit. An authorized retry of the
-- same pull preserves the time of first release. Replay cleanup keeps it.
create table game.record_releases (
  match_id text not null,
  seat smallint not null check (seat in (0,1)),
  recipient text references public.accounts(public_id) on delete set null,
  program text,
  released_at timestamptz not null default clock_timestamp(),
  primary key (match_id,seat)
);
revoke all on game.programs, game.record_releases
  from public, anon, authenticated, service_role, tcggym_statistics;
alter table game.programs enable row level security;
alter table game.record_releases enable row level security;
create policy referee_programs on game.programs for select to tcggym_referee using (true);
grant select on game.programs to tcggym_referee;

-- No edits to the selection after the deal. Refuse to persist a choice
-- for an unregistered seat, including when another seat replaces it.
create function game.check_program_choice() returns trigger
language plpgsql set search_path = pg_catalog as $$
declare
  data jsonb := convert_from(new.setup,'UTF8')::jsonb;
  chosen text := data->>'chosen_program';
  program integer := (data->>'program_seat')::integer;
begin
  if tg_op='UPDATE' and old.seed is not null and
      (chosen is distinct from (convert_from(old.setup,'UTF8')::jsonb->>'chosen_program')
       or new.player0 is distinct from old.player0 or new.player1 is distinct from old.player1
       or new.seed is distinct from old.seed) then
    raise check_violation using message='Deal already locked';
  end if;
  if chosen is not null and (tg_op='INSERT' or old.seed is null) and
    (not new.has_program_seat or new.player0 is null or new.player1 is null or
     not exists(select from game.programs where id=chosen and
       account_id=case program when 0 then new.player0 when 1 then new.player1 end)) then
    raise check_violation using message='Program does not match this room';
  end if;
  return new;
end$$;
create trigger check_program_choice after insert or update on game.matches
  for each row when (current_user='tcggym_referee') execute function game.check_program_choice();
revoke all on function game.check_program_choice() from public, anon, authenticated, service_role;

-- Last gate before responding. Lock the current key and program against
-- concurrent replacement. Recheck them even for logged pulls.
create function game.release_record(room text, caller text, key_hash jsonb, uptime bigint)
returns boolean language plpgsql security definer set search_path = pg_catalog as $$
declare
  m game.matches%rowtype;
  data jsonb;
  program integer;
  viewer integer;
  chosen text;
begin
  select * into m from game.matches where id=room and has_program_seat
    and finished_at is not null and seed is not null and result is not null
    and expires_at > clock_timestamp() and (player0=caller or player1=caller) for share;
  if not found then return false; end if;
  data := convert_from(m.setup,'UTF8')::jsonb;
  program := (data->>'program_seat')::integer;
  viewer := case when m.player0=caller then 0 else 1 end;
  if program is null or program not in (0,1) then return false; end if;
  if key_hash is not null and key_hash is distinct from data->'members'->viewer->'digest' then
    return false;
  end if;
  if viewer=program then
    chosen := data->>'chosen_program';
    if key_hash is null or chosen is null or uptime is null
       or uptime - (data->>'changed')::bigint >= 3600000 then return false; end if;
    perform 1 from game.programs where id=chosen and account_id=caller for share;
    if not found then return false; end if;
  end if;
  insert into game.record_releases(match_id,seat,recipient,program)
    values (room,viewer,caller,chosen) on conflict (match_id,seat) do nothing;
  return true;
end$$;
revoke all on function game.release_record(text,text,jsonb,bigint)
  from public, anon, authenticated, service_role, tcggym_statistics;
grant execute on function game.release_record(text,text,jsonb,bigint) to tcggym_referee;
