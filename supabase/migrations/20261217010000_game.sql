-- Apply as the migration owner. Keep "game" OUT of the Data API's exposed
-- schemas. Provision the login secret separately, never in a migration.
create role tcggym_referee login noinherit nosuperuser nocreatedb nocreaterole noreplication nobypassrls;
create schema game;
revoke all on schema game from public, anon, authenticated, service_role;
grant usage on schema game to tcggym_referee;

-- One direct/session connection owns the referee lock and this uptime clock.
-- Only the disposable test harness changes test_only.
create table game.referee (
  singleton boolean primary key default true check (singleton),
  uptime_ms bigint not null default 0 check (uptime_ms >= 0),
  last_finish_ms bigint check (last_finish_ms >= 0),
  test_only boolean not null default false
);
insert into game.referee default values;

-- Account links use the verified play pseudonym, never email or a bearer.
-- setup holds the pinned manifest, private recipes, seat key digests, clocks
-- and lobby state. The seed is a bit-preserving signed representation of u64.
create table game.matches (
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
  check (player0 <> player1),
  check ((seed is null) = (started_at is null)),
  check ((result is null) = (finished_at is null)),
  check (finished_at is null or started_at is not null),
  check (abandoned_at is null or started_at is null)
);
create index games_by_player0 on game.matches(player0, finished_at desc, id desc) where finished_at is not null;
create index games_by_player1 on game.matches(player1, finished_at desc, id desc) where finished_at is not null;
create index games_active on game.matches(id) where finished_at is null and abandoned_at is null;

-- One immutable row per accepted player command, including concession.
-- reply_frame points into the issuing seat's reconstructed stream.
create table game.commands (
  match_id text not null references game.matches(id) on delete cascade,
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
revoke all on all tables in schema game from public, anon, authenticated, service_role;
alter table game.referee enable row level security;
alter table game.matches enable row level security;
alter table game.commands enable row level security;
create policy referee_clock on game.referee to tcggym_referee using (true) with check (true);
create policy referee_matches on game.matches to tcggym_referee using (true) with check (true);
create policy referee_commands on game.commands to tcggym_referee using (true) with check (true);
grant select on all tables in schema game to tcggym_referee;
grant update (uptime_ms, last_finish_ms) on game.referee to tcggym_referee;
grant insert on game.matches, game.commands to tcggym_referee;
grant update (player0, player1, has_program_seat, seed, setup, revision, result, started_at, updated_at, finished_at, abandoned_at)
  on game.matches to tcggym_referee;
