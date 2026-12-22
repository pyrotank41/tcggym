#!/usr/bin/env bash
# Exercise the operator script without a network, credentials or a database.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export TCGGYM_PSQL="$tmp/sql" PATH="$tmp:$PATH" fixture="$tmp"
cat >"$tmp/sql" <<'EOF'
#!/usr/bin/env bash
echo "${!#}" >> "$fixture/queries"
case "${!#}" in
  "select slot||"*"||phase"*) if [[ -f $fixture/registered && "${!#}" != *"slot<>10)"* ]]; then echo "10 warming"; fi;;
  "select slot||"*"||machine"*) if [[ -f $fixture/registered ]]; then cat "$fixture/registered"; fi;;
  "begin;"*) jq -r '.config.env.TCGGYM_RELEASE_SLOT+"|"+.id' "$fixture"/referee-*.json >"$fixture/registered";;
  *".discard(10)") cut -d'|' -f2 "$fixture/registered";;
  *".discard("*) exit 1;;
  "select slot from "*) echo 1;;
  *"select machine"*"phase in"*) echo 00000000000010;;
  "select machine"*) echo 00000000000001;;
  "select fleet"*) if [[ -f $fixture/legacy ]]; then echo f; else echo t; fi;;
  "select count"*) echo 0;;

esac
EOF
cat >"$tmp/fly" <<'EOF'
#!/usr/bin/env bash
set -eu
case "$1 $2" in
  "machine list") jq -s . "$fixture"/*.json;;
  "machine create")
    image=$3 restart= start= stop=; shift 3
    while [[ $# -gt 0 ]]; do
      case "$1" in
        --name) name=$2;;
        -a) [[ $2 == tcggym-rooms* ]];;
        -r) region=$2;;
        --restart) restart=$2;;
        --autostart=*) start=${1#*=}; shift; continue;;
        --autostop=off) stop=false; shift; continue;;
        --vm-size) [[ "$2" == shared-cpu-1x ]];;
        --vm-memory) [[ "$2" == 256 ]];;
        --machine-config) config=$2;;
        *) exit 2;;
      esac
      shift 2
    done
    [[ ! -e "$fixture/$name.json" ]]
    jq --arg image "$image" --arg name "$name" --arg id "$(printf '%014d' "${name#referee-}")" \
      --arg region "$region" --arg restart "$restart" --arg start "$start" --arg stop "$stop" \
      'if $restart!="" then .restart={policy:$restart,max_retries:3} else . end
       | if $start!="" then .services[].autostart=($start=="true") else . end
       | if $stop!="" then .services[].autostop=false else . end
       | {name:$name,id:$id,state:"created",region:$region,config:(.+{image:$image,guest:{cpus:1,cpu_kind:"shared",memory_mb:256}})}' "$config" > "$fixture/$name.json"
    if [[ -f "$fixture/interrupt" && $name == referee-10 ]]; then exit 1; fi;;
  "machine stop") echo "$5" >> "$fixture/stopped";;
  "machine destroy") rm "$fixture/referee-${5#000000000000}.json";;
  "machine start")
    [[ "$5" == 00000000000010 && ! -e "$fixture/failstart" ]] || exit 1
    jq '.state="started"|.checks=[{status:"passing"}]' "$fixture/referee-10.json" > "$fixture/new"
    mv "$fixture/new" "$fixture/referee-10.json";;
  *) exit 2;;
esac
EOF
printf '#!/bin/sh\necho true\n' >"$tmp/curl"
chmod +x "$tmp"/{fly,sql,curl}
echo '{"id":"00000000000001","state":"started","checks":[{"status":"passing"}],"config":{"env":{"TCGGYM_ROOM_HOSTED":"1","TCGGYM_SESSIONS":"1"},"services":[{}]}}' > "$tmp/owner.json"
for channel in main beta; do
  app=tcggym-rooms; helpers=8
  if [[ "$channel" == beta ]]; then app+=-beta; helpers=0; fi
  run() { deploy/rooms/rollout.sh "$channel" "$@"; }
  image="registry.fly.io/$app@sha256:$(printf '%064d' 1)"
  touch "$tmp/interrupt"
  if run stage 10 "$image"; then exit 1; fi
  rm "$tmp/interrupt"
  if run stage 10 "${image%1}2" 2>"$tmp/reason"; then exit 1; fi
  grep -q mismatched "$tmp/reason"
  if run stage 10 "$image" 1 2>"$tmp/reason"; then exit 1; fi
  grep -q mismatched "$tmp/reason"
  touch "$tmp/failstart"
  if run stage 10 "$image"; then exit 1; fi
  rm "$tmp/failstart"
  if run stage 30 "$image" 2>"$tmp/reason"; then exit 1; fi
  grep -q '10 warming' "$tmp/reason"
  run stage 10 "$image"
  run stage 10 "$image"
  [[ $(grep -c 'prepare_release(10)' "$tmp/queries") == 1 ]]
  touch "$tmp/legacy"
  if run hold 2>"$tmp/reason"; then exit 1; fi
  grep -q -- '--force' "$tmp/reason"
  if grep -q 'hold(1,true)' "$tmp/queries"; then exit 1; fi
  run hold --force
  run resume
  rm "$tmp/legacy"
  run hold
  [[ $(grep -c 'hold(1,true)' "$tmp/queries") == 2 ]]
  run resume
  run status >/dev/null
  run promote 10 1
  jq -se --argjson count "$helpers" '
    length==$count+1 and .[0].state=="started" and .[0].config.services[0].autostart==false
    and all(.[];.config.env.TCGGYM_SESSIONS=="1" and .config.env.TCGGYM_MAX_ROOMS=="130")
    and all(.[];.config.services[0].autostart==false and .config.services[0].autostop==false)
    and all(.[];.config.restart=={policy:"on-failure",max_retries:10})
    and all(.[1:][];.state=="created")' "$tmp"/referee-*.json >/dev/null
  grep -q 'promote(1,10)' "$tmp/queries"
  grep -q 'hold(1,true)' "$tmp/queries"
  grep -q 'hold(1,false)' "$tmp/queries"
  grep -q 'HELD until' "$tmp/queries"
  if [[ "$channel" == main ]]; then
    grep -q 'front=10,asleep=true where slot=18' "$tmp/queries"
    jq -e '.config.env.TCGGYM_FRONT_ROOMS=="90"' "$tmp/referee-10.json" >/dev/null
  fi
  if run discard 1; then exit 1; fi
  run discard 10
  run discard 10
  [[ $(cat "$tmp/stopped") == 00000000000010 ]]
  [[ -z $(find "$tmp" -name 'referee-*.json') ]]
  rm "$tmp"/{queries,registered,stopped}
  echo "PASS $channel"
done
