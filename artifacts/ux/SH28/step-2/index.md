# SH28 step 2, Knock: FAIL

Issue: #9817. The link came from `share.start` through the Tailcat wrapper described in `../step-1/index.md`.

| Screen | What it showed |
| --- | --- |
| Mac A (owner) | Door row `Workstream`, age `0s`, no `needs you · @<login> knocks` (`A-door-after-knock.png`). `share.knocks` returned an empty list for 8+ minutes. |
| Mac B (guest) | The empty Project, "No Agents yet" and "Nothing selected" (`B-guest-window.png`). The App has no way to open a link; no knock wait showed. |

With the link sent as `share.open` over B's socket, the Knock stayed `proving`, `key: null`, no cause. It stayed so for a link that cannot resolve too. `gh api user`, `ssh-add -L` and `gh api user/keys` answered at once from the same shell.
