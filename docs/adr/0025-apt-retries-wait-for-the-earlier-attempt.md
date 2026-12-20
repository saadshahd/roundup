# An apt retry waits for the earlier attempt's process group

Status: Accepted

## Decision

`.github/actions/setup/apt-retry.sh` runs each apt attempt under `timeout 180`, which puts the attempt in its own process group (the group id is `timeout`'s pid). After a failed attempt it waits up to 10 s for that group to end, sends KILL to what remains, and starts the next attempt only when `kill -0 -- -<pid>` fails. The 180 s limit and the 4 attempts stay.

## Why

`timeout` kills only the attempt's `bash`. The `apt-get` or `dpkg` under it keeps running and holds dpkg's lock, so every later attempt failed on the lock within seconds (main run 50662051454). TERM first lets dpkg stop at a safe point; a killed install is repaired by the next attempt's `dpkg --configure -a`. Raising the timeout or the attempt count would hide the race, not remove it.
