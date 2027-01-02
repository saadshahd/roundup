<img src="apps/desktop/src-tauri/icons/icon.png" width="128" alt="">

# A Mac space for the coding agents you already run

roundup writes no code. Claude Code, Codex, OpenCode and Antigravity (agy) do the work in their own terminals; roundup brings you the next one that needs you, when you have capacity. No tab-checking.

![roundup on a Mac: a tag says the agent Upgrade Postgres is waiting. One click on its name at the top opens its terminal, one key answers it, and nobody is waiting until the next agent asks.](docs/readme-loop.gif)

```sh
curl -fsSL https://roundup.sh/install | sh
```

Needs macOS on Apple Silicon and Claude Code. The script also installs herdr-core, the terminal engine roundup runs on. Every release bundle is attested by GitHub Actions: verify a download with `gh attestation verify <file> --repo saadshahd/roundup`.

## Who it is for

- You run two or more terminal coding agents at once: Claude Code, Codex, OpenCode, Antigravity (agy).
- You are tired of tab-hunting to find the one that is waiting on you.
- You want the agents to wait for you, not interrupt you.

Not for you if you want an assistant that writes code itself, or if you are not on a Mac with Apple Silicon.

## What changes

| Today | With roundup |
|---|---|
| You lose track of which terminal is blocked on a prompt. | Each agent keeps its own terminal. Click the name at the top to open the next one that needs you. |
| You scan five windows for the one that is waiting. | The one that needs you comes to you; the rest wait. |
| Alerts and context switches break your flow. | Nothing pushes at you. You pull the next one when you have capacity. |

## Facts

- Local only: no accounts, sync or telemetry.
- For Claude Code and agy, the [moo.md](https://github.com/saadshahd/moo.md) plugins hope, hunch, hold, sound, craft, design and structure come along.
- Update from Settings › Updates.
- Public beta: expect rough edges.
- License: MIT.

Dev channel and building from source: [apps/site/install.md](apps/site/install.md).
