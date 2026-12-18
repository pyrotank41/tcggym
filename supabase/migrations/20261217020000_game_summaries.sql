-- Keep game private. The short-lived replay and durable summary have
-- independent lifetimes. A seat can be a person or a program.

alter table game.matches
  add column expires_at timestamptz,
  add column held_for_report boolean not null default false;
create index replay_expiry on game.matches(expires_at)
  where not held_for_report and expires_at is not null;
revoke insert on game.matches from tcggym_referee;
revoke update (has_program_seat) on game.matches from tcggym_referee;
grant insert (id,player0,player1,has_program_seat,seed,setup,revision,result,started_at,finished_at)
  on game.matches to tcggym_referee;

create function game.check_room() returns trigger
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
  on game.matches for each row execute function game.check_room();
revoke all on function game.check_room() from public, anon, authenticated, service_role;

-- There is intentionally no cascading reference to the replay. Only the
-- server's final transition inserts a summary. No seeds, moves or seat keys.
create table game.summaries (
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
  check (player0 <> player1)
);
create index history0 on game.summaries(player0,finished_at desc,match_id desc);
create index history1 on game.summaries(player1,finished_at desc,match_id desc);
revoke all on game.summaries from public, anon, authenticated, service_role;
alter table game.summaries enable row level security;
create policy record_summary on game.summaries for insert to tcggym_referee with check (true);
create policy read_history on game.summaries for select to tcggym_referee using (true);
grant insert on game.summaries to tcggym_referee;
grant select (match_id,player0,player1,has_program_seat,result,finished_at,manifest)
  on game.summaries to tcggym_referee;

-- History survives replay deletion. A pre-migration match lacking a
-- summary remains playable without inventing statistics for it.
create view game.history with (security_invoker=true) as
select s.match_id, s.player0, s.player1, s.has_program_seat, s.result, s.finished_at,
       exists(select from game.matches m where m.id=s.match_id and m.expires_at > now()) as replay_available,
       s.manifest->>'pack' as pack
from game.summaries s
union all
select m.id, m.player0, m.player1, m.has_program_seat, m.result, m.finished_at, m.expires_at > now(),
       convert_from(m.setup,'UTF8')::jsonb #>> '{manifest,pack}'
from game.matches m where m.finished_at is not null
  and not exists(select from game.summaries s where s.match_id=m.id);
revoke all on game.history from public, anon, authenticated, service_role;
grant select on game.history to tcggym_referee;

-- A referee cannot assign a summary to other seats or relabel a program
-- game. Check after the statement so the sibling match update is visible.
create function game.check_summary() returns trigger
language plpgsql set search_path = pg_catalog as $$
begin
  if not exists (select from game.matches m where m.id=new.match_id
    and m.player0 is not distinct from new.player0
    and m.player1 is not distinct from new.player1
    and m.has_program_seat=new.has_program_seat and m.started_at=new.started_at and m.finished_at=new.finished_at
    and convert_from(m.setup,'UTF8')::jsonb->'manifest'=new.manifest
    and m.result=new.result) then
    raise check_violation using message = 'Summary does not match the completed room';
  end if;
  return null;
end$$;
create trigger check_summary after insert on game.summaries
  for each row when (current_user = 'tcggym_referee') execute function game.check_summary();
revoke all on function game.check_summary() from public, anon, authenticated, service_role;

create role tcggym_statistics nologin noinherit nosuperuser nocreatedb nocreaterole noreplication nobypassrls;
grant usage on schema game to tcggym_statistics;
grant select on game.summaries to tcggym_statistics;
create policy stats_summary on game.summaries for select to tcggym_statistics using (true);

-- Trusted internal statistics queries use the summary for personal history.
-- Both players must still share and the deal must be in their current
-- sharing periods. Count each match once and each player across both seats.
create view game.community_matchups with (security_barrier=true) as
select s.manifest->>'pack' as pack, s.manifest->>'format' as format,
       s.leaders->>0 as leader0, s.leaders->>1 as leader1,
       count(distinct s.match_id) as games,
       count(distinct p.id) as players,
       count(distinct s.match_id) filter (where s.result->>'winner'='0') as wins0,
       count(distinct s.match_id) filter (where s.result->>'winner'='1') as wins1
from game.summaries s
join public.accounts a on a.public_id=s.player0 and a.community_stats and s.started_at >= a.community_stats_since
join public.accounts b on b.public_id=s.player1 and b.community_stats and s.started_at >= b.community_stats_since
cross join lateral (values (s.player0), (s.player1)) p(id)
where not s.has_program_seat and s.leaders->>0 is not null and s.leaders->>1 is not null
group by 1,2,3,4
having count(distinct s.match_id) >= 50 and count(distinct p.id) >= 10;
revoke all on game.community_matchups from public, anon, authenticated, service_role;
grant select on game.community_matchups to tcggym_statistics;

-- Manual, owner-only maintenance. Retain any pre-migration replay without
-- a summary until it can be reconstructed. Abandoned lobbies have no result.
create function game.delete_expired() returns bigint
language sql security invoker set search_path = pg_catalog as $$
  with removed as (
    delete from game.matches m where not held_for_report and expires_at <= now()
      and (abandoned_at is not null or (finished_at is not null and
           exists (select from game.summaries s where s.match_id=m.id)))
    returning 1
  ) select count(*) from removed
$$;
revoke all on function game.delete_expired() from public, anon, authenticated, service_role,
  tcggym_referee, tcggym_statistics;
