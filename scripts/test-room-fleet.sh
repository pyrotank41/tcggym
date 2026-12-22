#!/usr/bin/env bash
# Exercise the operator script without a network, credentials or a database.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export TCGGYM_PSQL="$tmp/sql" PATH="$tmp:$PATH" fixture="$tmp"
cat >"$tmp/sql" <<'EOF'
#!/usr/bin/env bash
case "${!#}" in
  "select slot from "*) echo 1;;
  *"select machine"*"phase in"*) echo 00000000000010;;
  "select machine"*) echo 00000000000001;;
  "select count"*) echo 0;;
  *) echo "${!#}" >> "$fixture/queries";;
esac
EOF
cat >"$tmp/fly" <<'EOF'
#!/usr/bin/env bash
set -eu
case "$1 $2" in
  "machine list") jq -s . "$fixture"/*.json;;
  "machine create")
    image=$3
    while [[ $# -gt 0 ]]; do
      case "$1" in
        --name) name=$2;;
        --vm-size) [[ "$2" == shared-cpu-1x ]];;
        --vm-memory) [[ "$2" == 256 ]];;
        --machine-config) config=$2;;
      esac
      shift
    done
    jq --arg image "$image" --arg name "$name" --arg id "$(printf '%014d' "${name#referee-}")" \
      '{name:$name,id:$id,state:"created",config:(.+{image:$image})}' "$config" > "$fixture/$name.json";;
  "machine start")
    [[ "$5" == 00000000000010 ]]
    jq '.state="started"|.checks=[{status:"passing"}]' "$fixture/referee-10.json" > "$fixture/new"
    mv "$fixture/new" "$fixture/referee-10.json";;
  *) exit 2;;
esac
EOF
printf '#!/bin/sh\necho true\n' >"$tmp/curl"
chmod +x "$tmp"/{fly,sql,curl}
echo '{"id":"00000000000001","state":"started","checks":[{"status":"passing"}],"config":{"env":{"TCGGYM_ROOM_HOSTED":"1","TCGGYM_SESSIONS":"1"},"services":[{}]}}' > "$tmp/owner.json"
for channel in main beta; do
  app=tcggym-rooms; helpers=7
  if [[ "$channel" == beta ]]; then app+=-beta; helpers=0; fi
  run() { deploy/rooms/rollout.sh "$channel" "$@"; }
  run stage 10 "registry.fly.io/$app@sha256:$(printf '%064d' 1)"
  run status >/dev/null
  run promote 10 1
  jq -se --argjson count "$helpers" '
    length==$count+1 and .[0].state=="started" and .[0].config.services[0].autostart==false
    and all(.[];.config.env.TCGGYM_SESSIONS=="1" and .config.env.TCGGYM_MAX_ROOMS=="130")
    and all(.[1:][];.state=="created" and .config.services[0].autostart)' "$tmp"/referee-*.json >/dev/null
  grep -q 'promote(1,10)' "$tmp/queries"
  if [[ "$channel" == main ]]; then grep -q 'front=10,asleep=true where slot=17' "$tmp/queries"; fi
  rm "$tmp"/referee-*.json "$tmp/queries"
  echo "PASS $channel"
done
