#!/usr/bin/env bash
# Build and push the immutable image separately. Never run a rolling deploy
# over these machines. Their ownership is tied to their individual IDs.
set -euo pipefail
umask 077
: "${TCGGYM_PSQL:?Set the path of the migration-owner psql wrapper}"
case "${1:-}" in
  main) app=tcggym-rooms; schema=game; toml=rooms;;
  beta) app=tcggym-rooms-beta; schema=game_beta; toml=rooms-beta;;
  *) echo "Expected main or beta" >&2; exit 2;;
esac
sql() { "$TCGGYM_PSQL" -qXAt -v ON_ERROR_STOP=1 -c "$1"; }
refuse() { echo "$*" >&2; exit 1; }
fleet() { fly machine list -a "$app" --json; }
active=$(sql "select slot from $schema.deployments where phase='active'")
[[ "$active" =~ ^[0-9]+$ ]] || refuse "No active front"
owner=$(sql "select machine from $schema.deployments where slot=$active")
[[ "$owner" =~ ^[a-f0-9]{14}$ ]] || refuse "Active front $active has no machine ID"
case "${2:-}" in
  status)
    sql "select d.slot,d.front,d.phase,d.machine,now()-d.heartbeat as age,
         case when d.hold_until>now() then 'HELD until '||d.hold_until end,
         d.accepting,d.rooms,d.asleep,d.retry_at,
         count(m.id) filter(where m.started_at is null),count(m.started_at),d.draining_since,d.retired_at
         from $schema.deployments d left join $schema.matches m
         on m.slot=d.slot and m.finished_at is null and m.abandoned_at is null
         group by d.slot order by d.slot"
    fleet | jq -r '.[]|[.id,.state,.checks[0].status,.config.image]|@tsv'
    exit;;
  hold|resume)
    pause=false
    if [[ $2 == hold ]]; then
      pause=true
      if [[ ${3:-} != --force ]]; then
        [[ $(sql "select fleet from $schema.deployments where slot=$active") == t ]] ||
          refuse "Pre-fleet front returns 500 for new rooms during a hold. Use hold --force to proceed."
      fi
    fi
    sql "select $schema.hold($active,$pause)"
    exit;;
  stage|promote|discard) n=${3:?Expected candidate slot}; [[ "$n" =~ ^[1-9][0-9]{0,7}$ ]] || refuse "Invalid slot";;
  *) echo "Expected status, hold, resume, discard SLOT, stage SLOT IMAGE [HELPERS], or promote SLOT EXPECTED_CURRENT" >&2; exit 2;;
esac
if [[ "$2" == discard ]]; then
  ids=$(sql "select $schema.discard($n)")
  while read -r id; do
    [[ "$id" =~ ^[a-f0-9]{14}$ ]] || refuse "Missing machine ID in group $n"
    state=$(fleet | jq -r --arg id "$id" '.[]|select(.id==$id)|.state')
    case "$state" in
      ""|destroyed) continue;;
      created|stopped) ;;
      *) fly machine stop -a "$app" "$id";;
    esac
    fly machine destroy -a "$app" "$id" --force
  done <<<"$ids"
  exit
fi
if [[ "$2" == stage ]]; then
  image=${4:?Expected registry.fly.io/app@sha256 digest}
  [[ "$image" =~ ^registry\.fly\.io/$app@sha256:[0-9a-f]{64}$ ]] || refuse "Expected a pinned $app digest"
  tmp=$(mktemp -d)
  trap 'rm -f "$tmp/config.json"; rmdir "$tmp"' EXIT
  # Capacity comes from the channel's reviewed fly.toml. Everything else is this
  # channel's running service, rules, and feature switches.
  # No credentials are copied. Fly injects the existing app secrets.
  toml="$(cd "$(dirname "$0")/../$toml" && pwd)/fly.toml"
  limit() {
    local v
    v=$(sed -nE "s/^ *$1 *= *\"?([0-9.]+)\"?\$/\1/p" "$toml")
    [[ "$v" =~ ^[0-9]+(\.[0-9]+)?$ ]] || { echo "Expected one $1 in $toml" >&2; exit 2; }
    echo "$v"
  }
  rooms=$(limit TCGGYM_MAX_ROOMS); connections=$(limit TCGGYM_MAX_CONNECTIONS)
  share=$(limit TCGGYM_CPU_SHARE); soft=$(limit soft_limit); hard=$(limit hard_limit)
  front=$(limit TCGGYM_FRONT_ROOMS); idle=$(limit TCGGYM_HELPER_IDLE_SECONDS)
  helpers=${5:-$(limit TCGGYM_HELPERS)}
  size=$(sed -nE 's/^ *size = "(shared-cpu-[0-9]+x)"$/\1/p' "$toml")
  mem=$(sed -nE 's/^ *memory = "([0-9]+)mb"$/\1/p' "$toml")
  [[ "$size" =~ ^shared-cpu-[0-9]+x$ && "$mem" =~ ^[0-9]+$ ]] || refuse "Invalid VM settings"
  [[ "$helpers" =~ ^(0|[1-9][0-9]?)$ && "$front" =~ ^[0-9]+$ && "$rooms" =~ ^[0-9]+$ ]] || refuse "Invalid helper count or room limits"
  if (( helpers == 0 )); then front=$rooms; fi
  (( helpers <= 13 && front <= rooms && n+helpers <= 100000000 )) || refuse "Invalid capacity or slot range"
  blocked=$(sql "select slot||' '||phase from $schema.deployments where front is null and slot>0
    and (phase='draining' or (phase='warming' and slot<>$n))")
  [[ -z "$blocked" ]] || refuse "Cannot stage while another group is warming or draining ($blocked). Wait for retirement or discard a never-promoted group."
  registered=$(sql "select slot||'|'||machine from $schema.deployments where phase='warming'
    and (slot=$n and front is null or front=$n) order by slot")
  if [[ -n "$registered" ]]; then
    [[ $(wc -l <<<"$registered") -eq $((helpers+1)) ]] || refuse "Group $n has a different helper count"
  else
    [[ $(sql "select count(*) from $schema.deployments where slot between $n and $((n+helpers))") == 0 ]] || refuse "Slots $n through $((n+helpers)) are already in use"
  fi
  config=$(fleet | jq -e --arg owner "$owner" --arg rooms "$rooms" --arg connections "$connections" \
    --arg front "$front" --arg idle "$idle" --arg helpers "$helpers" \
    --arg share "$share" --argjson soft "$soft" --argjson hard "$hard" '
    .[]|select(.id==$owner and .state=="started" and .checks[0].status=="passing")
    | .config | select(.env.TCGGYM_ROOM_HOSTED=="1" and (.services|length)==1)
    | {env:(.env+{TCGGYM_HELPERS:$helpers,TCGGYM_FRONT_ROOMS:$front,TCGGYM_HELPER_IDLE_SECONDS:$idle,
          TCGGYM_MAX_ROOMS:$rooms,TCGGYM_MAX_CONNECTIONS:$connections,TCGGYM_CPU_SHARE:$share}),services:(.services
        | .[0].concurrency={type:"requests",soft_limit:$soft,hard_limit:$hard}
        | .[0].autostop=false | .[0].min_machines_running=0),
        restart:{policy:"on-failure",max_retries:10}}') || refuse "Active front is unhealthy or its settings are incompatible"
  lookup() { fleet | jq -c --arg n "$1" '[.[]|select(.name=="referee-"+$n)]'; }
  provision=begin
  for ((slot=n; slot<=n+helpers; slot++)); do
    parent=null; asleep=false
    if (( slot != n )); then parent=$n; asleep=true; fi
    jq --arg slot "$slot" '.env.TCGGYM_RELEASE_SLOT=$slot | .services[0].autostart=false' <<<"$config" > "$tmp/config.json"
    found=$(lookup "$slot")
    if [[ "$found" == '[]' && -z "$registered" ]]; then
      # flyctl replaces the whole restart block if --restart is set.
      fly machine create "$image" --name "referee-$slot" -a "$app" -r ord --vm-size "$size" \
        --vm-memory "$mem" --machine-config "$tmp/config.json"
      found=$(lookup "$slot")
    fi
    machine=$(jq -er --arg image "$image" --slurpfile want "$tmp/config.json" \
      --argjson mem "$mem" --arg size "$size" '
      select(length==1)|.[0]|select(.region=="ord" and .config.image==$image
        and .config.env==$want[0].env and .config.services==$want[0].services
        and .config.restart==$want[0].restart and .config.guest.memory_mb==$mem
        and .config.guest.cpu_kind=="shared" and ("shared-cpu-"+(.config.guest.cpus|tostring)+"x")==$size)
      |.id' <<<"$found") || refuse "Missing or mismatched referee-$slot. Check image, region, VM and service settings."
    [[ "$machine" =~ ^[a-f0-9]{14}$ ]] || refuse "Invalid machine ID for slot $slot"
    state=$(jq -r '.[0].state' <<<"$found")
    if [[ -n "$registered" ]]; then
      grep -Fxq "$slot|$machine" <<<"$registered" || refuse "Machine differs from registered slot $slot"
    fi
    if (( slot == n )); then
      id=$machine; front_state=$state
      [[ $state == created || $state == stopped || ( -n $registered && $state == started ) ]] || refuse "Front $slot is $state"
    else
      [[ $state == created || $state == stopped ]] || refuse "Helper $slot is $state"
    fi
    provision+=";select $schema.prepare_release($slot);update $schema.deployments
      set machine='$machine',front=$parent,asleep=$asleep where slot=$slot"
  done
  if [[ -z "$registered" ]]; then sql "$provision;commit;"; fi
  if [[ "$front_state" != started ]]; then fly machine start -a "$app" "$id"; fi
  exit
fi
test "$active" = "${4:?Expected current slot}"
id=$(sql "select machine from $schema.deployments where slot=$n and front is null and phase in ('warming','draining') and heartbeat>now()-interval '15 seconds'")
[[ "$id" =~ ^[a-f0-9]{14}$ ]]
fleet | jq -e --arg id "$id" --arg n "$n" 'any(.[];.id==$id and .state=="started" and
    .config.env.TCGGYM_RELEASE_SLOT==$n and .checks[0].status=="passing")' >/dev/null
test "$(curl -fsS --max-time 8 -H "fly-force-instance-id: $id" "https://$app.fly.dev/healthz")" = true
if [[ "$active" != 0 ]]; then
  sql "select $schema.promote($active,$n)"
  exit
fi
# The pre-rollout image cannot forward traffic or retire itself. Bootstrap
# once at an empty window. The function rechecks occupancy under its lock.
test "$(sql "select count(*) from $schema.matches where finished_at is null and abandoned_at is null")" = 0
fly machine cordon -a "$app" "$owner"
if ! sql "select $schema.promote(0,$n)"; then
  if [[ "$(sql "select slot from $schema.deployments where phase='active'")" == 0 ]]; then
    fly machine uncordon -a "$app" "$owner"
  fi
  exit 1
fi
echo "Legacy owner cordoned. Verify live health and sign-in before stopping it."
