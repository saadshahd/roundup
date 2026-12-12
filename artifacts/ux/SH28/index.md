# SH28 two Macs on one Mac: result

Source: #9680. Built from `main` at `74f6cacb33` (not `f32f5c37c`).

| Step | Result | Issue |
| --- | --- | --- |
| 1 Share | FAIL | #9816 |
| 2 Knock | FAIL | #9817 |
| 3 Compare 4 words | not run (blocked by 2) | |
| 4 Accept | not run (blocked by 2) | |
| 5 Edit from both sides | not run; also unproven: same login | |
| 6 Remove the Guest | not run (blocked by 2) | |
| 7 Owner asleep | not run (blocked by 2) | |
| 8 Revoke the link | not run (blocked by 2) | |

## How it ran

- Mac A and Mac B were two debug-built dev bundles (`dev.roundup.sh28a`, `dev.roundup.sh28b`) in one macOS login, each with its own data folder and Daemon socket. The owner's installed App and Daemon were not touched.
- Not proven: a separate macOS login. Both sides used one GitHub account and one ssh key, held in a private ssh-agent for B.
- The bundles came from the installed App's folder with `roundup`, `rupd` and `rup` replaced by this build; `tailcat` was a wrapper around the installed v0.8.0 (see step 1).
- Where the App has no screen for a step (Share link, opening a link), the Daemon socket was called directly.
- No private key and no Tailcat address is in these files.

## Findings beside the steps

- Stage Manager is on: a window that is not on stage cannot be captured, so each capture first brought that window to the front.
- Tailcat keys live in `~/Library/Application Support/tailcat/keys` as `roundup-<workstream id>`: two Daemons on one Mac name the same key when their Workstreams share an id (recorded in #9816).
- Each dev Daemon started `herdr-core connect --session roundup`, the session name the installed App uses; not checked further.
- The Daemon sockets did not collide: each is `roundup-<App pid>.sock`.
