-- Game records for the beta room referee (rooms in beta formats). Same shape as "game", in a schema of its
-- own with its own login, uptime row and writer lock, so the main referee never loads a beta game and beta
-- games never reach statistics. Every match and summary row is marked beta. Apply as the migration owner.
-- Keep "game_beta" OUT of the Data API's exposed schemas. Provision the login secret separately.
create role tcggym_beta_referee login noinherit nosuperuser nocreatedb nocreaterole noreplication nobypassrls;
create schema game_beta;
revoke all on schema game_beta from public, anon, authenticated, service_role;
grant usage on schema game_beta to tcggym_beta_referee;

create table game_beta.referee (
  singleton boolean primary key default true check (singleton),
  uptime_ms bigint not null default 0 check (uptime_ms >= 0),
  last_finish_ms bigint check (last_finish_ms >= 0),
  test_only boolean not null default false
);
insert into game_beta.referee default values;

create table game_beta.matches (
  id text primary key check (id ~ '^[A-Z2-9]{12}$'),
  player0 text references public.accounts(public_id) on delete set null,
  player1 text references public.accounts(public_id) on delete set null,
  has_program_seat boolean not null,
  seed bigint,
  setup bytea not null,
  revision integer not null check (revision >= 0),
  result jsonb,
  created_at timestamptz not null default now(),
  started_at timestamptz,
  updated_at timestamptz not null default now(),
  finished_at timestamptz,
  abandoned_at timestamptz,
  expires_at timestamptz,
  held_for_report boolean not null default false,
  beta boolean not null default true check (beta),
  check (player0 <> player1),
  check ((seed is null) = (started_at is null)),
  check ((result is null) = (finished_at is null)),
  check (finished_at is null or started_at is not null),
  check (abandoned_at is null or started_at is null)
);
create index beta_games_by_player0 on game_beta.matches(player0, finished_at desc, id desc) where finished_at is not null;
create index beta_games_by_player1 on game_beta.matches(player1, finished_at desc, id desc) where finished_at is not null;
create index beta_games_active on game_beta.matches(id) where finished_at is null and abandoned_at is null;
create index beta_replay_expiry on game_beta.matches(expires_at) where not held_for_report and expires_at is not null;

create table game_beta.commands (
  match_id text not null references game_beta.matches(id) on delete cascade,
  revision integer not null check (revision > 0),
  seat smallint not null check (seat in (0,1)),
  command_id bigint not null,
  decision_revision integer not null check (decision_revision >= 0),
  decision bytea not null,
  fingerprint bytea not null check (octet_length(fingerprint) = 32),
  reply_frame integer not null check (reply_frame = decision_revision + 1),
  elapsed_ms bigint not null check (elapsed_ms >= 0),
  created_at timestamptz not null default now(),
  primary key (match_id, revision),
  unique(match_id, seat, command_id)
);

create table game_beta.summaries (
  match_id text primary key,
  player0 text references public.accounts(public_id) on delete set null,
  player1 text references public.accounts(public_id) on delete set null,
  has_program_seat boolean not null,
  decks jsonb not null check (jsonb_array_length(decks)=2),
  leaders jsonb not null check (jsonb_array_length(leaders)=2),
  result jsonb not null check (result ? 'winner' and result ? 'reason'),
  turn_count bigint not null check (turn_count >= 0),
  elapsed_ms bigint not null check (elapsed_ms >= 0),
  timer jsonb not null,
  manifest jsonb not null,
  started_at timestamptz not null,
  finished_at timestamptz not null check (finished_at >= started_at),
  beta boolean not null default true check (beta),
  check (player0 <> player1)
);
create index beta_history0 on game_beta.summaries(player0,finished_at desc,match_id desc);
create index beta_history1 on game_beta.summaries(player1,finished_at desc,match_id desc);

-- Program accounts are never assigned here: beta rooms have no registered programs.
create table game_beta.programs (
  id text primary key check (id ~ '^[a-z][a-z0-9_-]{0,47}$'),
  account_id text not null unique references public.accounts(public_id) on delete cascade
);
create table game_beta.record_releases (
  match_id text not null,
  seat smallint not null check (seat in (0,1)),
  recipient text references public.accounts(public_id) on delete set null,
  program text,
  released_at timestamptz not null default clock_timestamp(),
  primary key (match_id,seat)
);

create function game_beta.check_room() returns trigger
language plpgsql set search_path = pg_catalog as $$
declare
  data jsonb := convert_from(new.setup,'UTF8')::jsonb;
  seats jsonb := data->'members';
  reserved integer := (data->>'program_seat')::integer;
begin
  if new.has_program_seat <> (reserved is not null) or reserved not in (0,1)
    or jsonb_typeof(seats) is distinct from 'array' or jsonb_array_length(seats) <> 2 then
    raise check_violation using message = 'Invalid seat reservation';
  end if;
  for i in 0..1 loop
    if seats->i = 'null'::jsonb then
      if new.seed is not null then raise check_violation using message = 'Missing seat'; end if;
    elsif jsonb_typeof(seats->i) <> 'object'
       or ((seats->i->>'program') is not null) <> (reserved is not distinct from i) then
      raise check_violation using message = 'Occupant does not match reservation';
    end if;
  end loop;
  if tg_op = 'UPDATE' and
     (new.has_program_seat <> old.has_program_seat
      or reserved is distinct from (convert_from(old.setup,'UTF8')::jsonb->>'program_seat')::integer
      or data->'manifest' is distinct from (convert_from(old.setup,'UTF8')::jsonb->'manifest')
      or (old.started_at is not null and new.started_at is distinct from old.started_at)
      or (old.finished_at is not null and
          (new.finished_at is distinct from old.finished_at or new.result is distinct from old.result))) then
    raise check_violation using message = 'Locked room';
  end if;
  new.expires_at := coalesce(new.finished_at + interval '720 hours', new.abandoned_at);
  return new;
end$$;
create trigger check_room before insert or update of has_program_seat, setup, seed, result, started_at, finished_at, abandoned_at
  on game_beta.matches for each row execute function game_beta.check_room();

create function game_beta.check_summary() returns trigger
language plpgsql set search_path = pg_catalog as $$
begin
  if not exists (select from game_beta.matches m where m.id=new.match_id
    and m.player0 is not distinct from new.player0
    and m.player1 is not distinct from new.player1
    and m.has_program_seat=new.has_program_seat and m.started_at=new.started_at and m.finished_at=new.finished_at
    and convert_from(m.setup,'UTF8')::jsonb->'manifest'=new.manifest
    and m.result=new.result) then
    raise check_violation using message = 'Summary does not match the completed room';
  end if;
  return null;
end$$;
create trigger check_summary after insert on game_beta.summaries
  for each row when (current_user = 'tcggym_beta_referee') execute function game_beta.check_summary();

create function game_beta.check_program_choice() returns trigger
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
     not exists(select from game_beta.programs where id=chosen and
       account_id=case program when 0 then new.player0 when 1 then new.player1 end)) then
    raise check_violation using message='Program does not match this room';
  end if;
  return new;
end$$;
create trigger check_program_choice after insert or update on game_beta.matches
  for each row when (current_user='tcggym_beta_referee') execute function game_beta.check_program_choice();

create function game_beta.release_record(room text, caller text, key_hash jsonb, uptime bigint)
returns boolean language plpgsql security definer set search_path = pg_catalog as $$
declare
  m game_beta.matches%rowtype;
  data jsonb;
  program integer;
  viewer integer;
  chosen text;
begin
  select * into m from game_beta.matches where id=room and has_program_seat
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
    perform 1 from game_beta.programs where id=chosen and account_id=caller for share;
    if not found then return false; end if;
  end if;
  insert into game_beta.record_releases(match_id,seat,recipient,program)
    values (room,viewer,caller,chosen) on conflict (match_id,seat) do nothing;
  return true;
end$$;

create view game_beta.history with (security_invoker=true) as
select s.match_id, s.player0, s.player1, s.has_program_seat, s.result, s.finished_at,
       exists(select from game_beta.matches m where m.id=s.match_id and m.expires_at > now()) as replay_available,
       s.manifest->>'pack' as pack
from game_beta.summaries s
union all
select m.id, m.player0, m.player1, m.has_program_seat, m.result, m.finished_at, m.expires_at > now(),
       convert_from(m.setup,'UTF8')::jsonb #>> '{manifest,pack}'
from game_beta.matches m where m.finished_at is not null
  and not exists(select from game_beta.summaries s where s.match_id=m.id);

create function game_beta.delete_expired() returns bigint
language sql security invoker set search_path = pg_catalog as $$
  with removed as (
    delete from game_beta.matches m where not held_for_report and expires_at <= now()
      and (abandoned_at is not null or (finished_at is not null and
           exists (select from game_beta.summaries s where s.match_id=m.id)))
    returning 1
  ) select count(*) from removed
$$;

-- Grants: the beta referee gets exactly what the main referee has on "game", and nothing on "game".
-- No statistics role reads beta games.
revoke all on all tables in schema game_beta from public, anon, authenticated, service_role;
revoke all on all functions in schema game_beta from public, anon, authenticated, service_role;
alter table game_beta.referee enable row level security;
alter table game_beta.matches enable row level security;
alter table game_beta.commands enable row level security;
alter table game_beta.summaries enable row level security;
alter table game_beta.programs enable row level security;
alter table game_beta.record_releases enable row level security;
create policy referee_clock on game_beta.referee to tcggym_beta_referee using (true) with check (true);
create policy referee_matches on game_beta.matches to tcggym_beta_referee using (true) with check (true);
create policy referee_commands on game_beta.commands to tcggym_beta_referee using (true) with check (true);
create policy record_summary on game_beta.summaries for insert to tcggym_beta_referee with check (true);
create policy read_history on game_beta.summaries for select to tcggym_beta_referee using (true);
create policy referee_programs on game_beta.programs for select to tcggym_beta_referee using (true);
grant select on game_beta.referee, game_beta.matches, game_beta.commands, game_beta.programs, game_beta.history
  to tcggym_beta_referee;
grant update (uptime_ms, last_finish_ms) on game_beta.referee to tcggym_beta_referee;
grant insert (id,player0,player1,has_program_seat,seed,setup,revision,result,started_at,finished_at)
  on game_beta.matches to tcggym_beta_referee;
grant update (player0, player1, seed, setup, revision, result, started_at, updated_at, finished_at, abandoned_at)
  on game_beta.matches to tcggym_beta_referee;
grant insert on game_beta.commands, game_beta.summaries to tcggym_beta_referee;
grant select (match_id,player0,player1,has_program_seat,result,finished_at,manifest,beta)
  on game_beta.summaries to tcggym_beta_referee;
grant execute on function game_beta.release_record(text,text,jsonb,bigint) to tcggym_beta_referee;
revoke all on function game_beta.delete_expired() from tcggym_beta_referee;
