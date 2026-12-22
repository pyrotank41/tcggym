#!/usr/bin/env bash
# Never accepts a database URL. Start and tear down our own small TLS cluster.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
if [[ $# -gt 1 || ( $# -eq 1 && $1 != --serve && $1 != --rollout && $1 != --desktop ) ]]; then
  echo "Usage: $0 [--serve|--desktop|--rollout]" >&2
  exit 2
fi
pg=${PG_BIN:-$(pg_config --bindir)}
tmp=$(mktemp -d /tmp/tcggym-pg.XXXXXXXX)
data=$tmp/data
cleanup() {
  if [[ -f "$data/postmaster.pid" ]]; then
    "$pg/pg_ctl" -D "$data" -m fast -w stop >/dev/null
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT
unset TCGGYM_ROOM_PACKS
unset PGHOST PGHOSTADDR PGDATABASE PGSERVICE PGUSER PGOPTIONS PGPASSWORD PGPASSFILE
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
nice -n 12 "$pg/initdb" -D "$data" -U postgres -E UTF8 --locale=C --auth-local=trust --auth-host=reject >/dev/null
cat > "$data/pg_hba.conf" <<'EOF'
local all postgres trust
hostssl postgres tcggym_referee 127.0.0.1/32 scram-sha-256
hostssl postgres tcggym_beta_referee 127.0.0.1/32 scram-sha-256
EOF
(
  cd "$tmp"
  openssl req -new -newkey rsa:2048 -nodes -x509 -days 1 -sha256 -subj '/CN=Temporary local test CA' -keyout ca.key -out ca.pem 2>cert.log
  openssl req -new -newkey rsa:2048 -nodes -subj '/CN=localhost' -keyout server.key -out server.csr 2>>cert.log
  printf '%s\n' 'subjectAltName=DNS:localhost,IP:127.0.0.1' 'extendedKeyUsage=serverAuth' 'basicConstraints=CA:FALSE' > extensions
  openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 1 -sha256 -extfile extensions -out server.pem 2>>cert.log
)
cat >> "$data/postgresql.conf" <<EOF
listen_addresses = '127.0.0.1'
port = $port
unix_socket_directories = '$tmp'
ssl = on
ssl_cert_file = '$tmp/server.pem'
ssl_key_file = '$tmp/server.key'
shared_buffers = '16MB'
max_connections = 8
max_parallel_workers = 0
jit = off
EOF
nice -n 12 "$pg/pg_ctl" -D "$data" -l "$tmp/postgres.log" -w start >/dev/null
admin() { "$pg/psql" -X -q -v ON_ERROR_STOP=1 -h "$tmp" -p "$port" -d postgres -U postgres "$@"; }
for file in supabase/tests/room-fixture.sql supabase/migrations/*.sql supabase/seed.sql supabase/tests/{accounts,play-shortcuts,head-to-head,game}.sql; do
  if [[ ${1:-} == --rollout && $file == */20261222000000_referee_fleet.sql ]]; then
    # Run the previous release's prepared checkpoint on a busy connection.
    # Force one timeout, then retry the whole migration under traffic.
    checkpoint=$(sed -n '/^const CHECKPOINT: /,/";$/p' crates/tcggym-server/src/host/store.rs | sed '1d;$s/";$/;/')
    admin >"$tmp/writer.log" <<SQL &
set role tcggym_referee;
prepare checkpoint(text[],bytea[],text[],bigint,int[]) as $checkpoint
begin;
execute checkpoint('{}','{}','{}',0,'{}');
\! touch "$tmp/writing"
select pg_sleep(1);
commit;
select 'execute checkpoint(''{}'',''{}'',''{}'',0,''{}'')' from generate_series(1,2000) \gexec
SQL
    writer=$!
    for ((i=0; i<500; i++)); do [[ -f "$tmp/writing" ]] && break; sleep .01; done
    [[ -f "$tmp/writing" ]]
    if admin -f "$file" 2>"$tmp/timeout"; then echo "Expected migration timeout" >&2; exit 1; fi
    grep -q 'lock timeout' "$tmp/timeout"
    [[ $(admin -Atc "select count(*) from information_schema.columns where table_schema in ('game','game_beta') and table_name='deployments' and column_name='front'") == 0 ]]
    for ((i=0; i<10; i++)); do
      if admin -f "$file" 2>"$tmp/retry"; then break; fi
      grep -q 'lock timeout' "$tmp/retry" || { cat "$tmp/retry" >&2; exit 1; }
    done
    wait "$writer"
    (( i < 10 ))
    echo "PASS lock timeout, migration retry and 2000 checkpoints"
    # Explain the actual retry lookup, including both partial-index predicates.
    lookup=$(sed -n '/select m.slot into chosen/,/limit 1;/p' "$file" |
      sed "s/into chosen//;s/@ns/game/g;s/d.front=door/d.front=10/;s/m.player0=person/m.player0='guest'/")
    expiry=$(sed -n '/update session_hub.sessions set closed_at=now(),ending=.idle./,/;/p' crates/tcggym-server/src/host/sessions.rs)
    admin -At >"$tmp/plan" <<SQL
begin;
set local session_replication_role=replica;
insert into game.matches(id,has_program_seat,seed,setup,revision,result,started_at,finished_at)
select translate(lpad(i::text,12,'A'),'01','BC'),false,i,'{}',1,'{}',now(),now()
from generate_series(1,50000) i;
analyze game.matches;
explain $lookup
insert into session_hub.sessions(id,closed_at) select i::text,now() from generate_series(1,50000) i;
analyze session_hub.sessions;
explain $expiry
rollback;
SQL
    grep 'owned_games' "$tmp/plan" || { cat "$tmp/plan"; exit 1; }
    grep 'idle_sessions' "$tmp/plan" || { cat "$tmp/plan"; exit 1; }
    echo "PASS lobby lookup and idle expiry with 50000 finished games and closed sessions"
  else
    admin -f "$file"
  fi
  echo "PASS $file"
done
python3 scripts/test-invite-player.py | admin >/dev/null
echo "PASS scripts/test-invite-player.py"
export local_pw=$(openssl rand -hex 24) beta_pw=$(openssl rand -hex 24)
admin <<'SQL'
\getenv pw local_pw
\getenv beta beta_pw
alter role tcggym_referee password :'pw';
alter role tcggym_beta_referee password :'beta';
SQL
export TCGGYM_TEST_DATABASE_URL="postgresql://tcggym_referee:$local_pw@localhost:$port/postgres?sslmode=require"
export TCGGYM_TEST_BETA_DATABASE_URL="postgresql://tcggym_beta_referee:$beta_pw@localhost:$port/postgres?sslmode=require"
unset local_pw beta_pw
export TCGGYM_TEST_CA="$tmp/ca.pem"
if [[ ${1:-} == --serve ]]; then
  unset TCGGYM_SUPABASE_PROJECT_REF TCGGYM_SUPABASE_PUBLISHABLE_KEY
  export TCGGYM_LOOPBACK_TEST=1 TCGGYM_DATABASE_URL="$TCGGYM_TEST_DATABASE_URL" TCGGYM_DATABASE_CA_FILE="$TCGGYM_TEST_CA"
  nice -n 12 cargo run --offline --locked -j 2 -p tcggym-server --features tcggym-app/test-game
  exit
fi
export TCGGYM_TEST_PLAYERS=$(admin -Atc "select string_agg(public_id,',' order by user_id) from public.accounts")
if [[ ${1:-} == --rollout ]]; then
  export TCGGYM_ROLLOUT_TEST="$tmp" TCGGYM_ROLLOUT_PSQL="$pg/psql" TCGGYM_ROLLOUT_PORT="$port"
  nice -n 12 cargo test --offline --locked -j 2 -p tcggym-server --lib release_rollout -- --ignored --nocapture --test-threads=1
  exit
fi
if [[ ${1:-} == --desktop ]]; then
  export TCGGYM_TEST_DOWNLOADS="$tmp/downloads"
  mkdir "$TCGGYM_TEST_DOWNLOADS"
fi
nice -n 12 cargo test --offline --locked -j 2 -p tcggym-server --lib -- --ignored --nocapture --test-threads=1
admin -f supabase/tests/game-summaries.sql
echo 'PASS supabase/tests/game-summaries.sql'
if [[ ${1:-} == --desktop ]]; then
  unset TCGGYM_TEST_DATABASE_URL TCGGYM_TEST_BETA_DATABASE_URL TCGGYM_TEST_PLAYERS TCGGYM_TEST_CA
  nice -n 12 cargo test --offline --locked -j 2 -p tcggym-desktop --lib downloaded_files_open_offline -- --ignored --test-threads=1
fi
