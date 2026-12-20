#!/usr/bin/env bash
set -u

gone() { ! kill -0 -- "-$1" 2>/dev/null; }

rc=1
for attempt in 1 2 3 4; do
  timeout 180 bash -c "$1" &
  pid=$!
  wait "$pid" && exit 0
  rc=$?
  for _ in $(seq 10); do gone "$pid" && break; sleep 1; done
  gone "$pid" || kill -KILL -- "-$pid" 2>/dev/null
  until gone "$pid"; do sleep 0.2; done
done
exit "$rc"
