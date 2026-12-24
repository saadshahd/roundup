#!/usr/bin/env bash
set -u

gone() { ! kill -0 -- "-$1" 2>/dev/null; }

lock=${APT_LOCK:-/var/lib/dpkg/lock-frontend}
wait_s=${APT_LOCK_WAIT:-300}

held() { fuser -s "$lock" 2>/dev/null; }

wait_for_lock() {
  local waited=0
  while held; do
    if [ "$waited" -ge "$wait_s" ]; then
      echo "dpkg lock $lock still held after ${wait_s}s by:" >&2
      ps -o pid=,args= -p "$(fuser "$lock" 2>/dev/null | tr -s ' ' ',' | sed 's/^,//;s/,$//')" >&2
      return 1
    fi
    sleep 1
    waited=$((waited + 1))
  done
}

rc=1
for attempt in 1 2 3 4; do
  wait_for_lock || exit 1
  timeout 180 bash -c "$1" &
  pid=$!
  wait "$pid" && exit 0
  rc=$?
  for _ in $(seq 10); do gone "$pid" && break; sleep 1; done
  gone "$pid" || kill -KILL -- "-$pid" 2>/dev/null
  until gone "$pid"; do sleep 0.2; done
done
exit "$rc"
