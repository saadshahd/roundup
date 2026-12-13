---
title: "Install"
---

# Install

Install roundup and start your first Project.

## Overview

Stable installs with one line; see the README. Dev and Source steps follow.

## Reference

Dev installs next to Stable and never shares data with it. Install herdr-core first, with no admin rights: `curl -fsSL https://releases.herdr.dev/core/install.sh | sh`.

### Dev

The rolling `dev` release holds one `roundup-dev_0.1.0-dev.<n>_aarch64.app.tar.gz`.

```sh
mkdir -p ~/Applications
gh release download dev -R saadshahd/roundup -p 'roundup-dev_*_aarch64.app.tar.gz' -O - | tar -xz -C ~/Applications
```

Without a Fork, Dev starts nothing. Install Stable and open it first, then run this in a Terminal inside Stable (it copies the live data through Stable's Daemon, whose socket a plain shell cannot find: "no Daemon answered at ~/.roundup/rupd.sock"; `echo $RUPD_SOCKET` there prints a path):

```sh
"$HOME/Applications/Roundup Dev.app/Contents/MacOS/rup" data fork ~/.roundup/forks/dev --name Dev --colour violet
```

Then open Dev: `open ~/Applications/"Roundup Dev.app"`.

### Source

Contributors build from a checkout with `just app <project>`.

### Source

Contributors build from a checkout with `just app <project>`.
