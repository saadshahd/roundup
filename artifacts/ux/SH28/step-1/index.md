# SH28 step 1, Share: FAIL

Issue: #9816.

| Screen | What it showed |
| --- | --- |
| Mac A (owner) | Workstream menu with no `Share…` item: Start YOLO, Stop, Open directory, Open in editor, Copy link, Rename, Alerts, No phone access, Add, Remove (`A-workstream-menu.png`). No sheet, link, expiry or People list could open. |
| Mac B (guest) | Not involved. |

Over the Daemon socket, `share.start` answered `tailcat failed: tailcat printed no address`. Tailcat v0.8.0 prints the address on stderr; rupd reads stdout. A wrapper script in the dev bundle's `tailcat` slot, copying the `Server listening` line to stdout, made `share.start` return a link, so step 2 could be tried. The link is not recorded here.
