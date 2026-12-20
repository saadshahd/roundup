#!/usr/bin/env bash
# CI7615a: `apt-retry.sh <command>` runs the command up to 4 times, each attempt with 3 min, and exits 0 on the first success.
# `timeout` kills only the attempt's own bash: the apt-get or dpkg under it keeps running and holds dpkg's lock, so the next
# attempt would fail on the lock at once and spend all its retries in seconds. `timeout` puts the attempt in its own process
# group (the group id is its pid), so each retry starts only after every process of the earlier attempt is gone.
set -u

gone() { ! kill -0 -- "-$1" 2>/dev/null; }

rc=1
for attempt in 1 2 3 4; do
  timeout 180 bash -c "$1" &
  pid=$!
  wait "$pid" && exit 0
  rc=$?
  # `timeout` sent the group TERM; give dpkg 10 s to stop at a safe point, then KILL: the next attempt's `dpkg --configure -a` repairs a killed install.
  for _ in $(seq 10); do gone "$pid" && break; sleep 1; done
  gone "$pid" || kill -KILL -- "-$pid" 2>/dev/null
  until gone "$pid"; do sleep 0.2; done
done
exit "$rc"
