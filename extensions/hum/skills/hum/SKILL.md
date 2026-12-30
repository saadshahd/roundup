---
name: hum
description: Hand a roundup Todo to hum, which runs its steps as Agents on this Mac or on GitHub CI. Use when asked to have hum do a Todo, turn hum on in a Project, or set up CI for hum.
---

# hum in roundup

hum ships with roundup as an Extension. It owns a Todo, runs the Todo's steps as Agents, and asks the user on the Todo's thread when it needs an answer. It rebuilds nothing of your Agent program.

## Turn hum on

hum runs only in Projects where it is on.

1. Open the Project's settings page and switch `hum` on. The first turn-on in any Project asks the user to approve hum's capabilities; wait for that answer.
2. Set `Where it runs` to `This Mac` or `GitHub CI`. GitHub CI is refused for a public repo; the page says why.
3. Leave the two opt-in switches (`Note to a running CI Agent`, `Continue a CI Agent on this Mac`) off unless the user asks.

The first time hum runs in a Project, it starts one setup Agent the user talks with: it asks where hum runs, sets up GitHub CI where chosen, and sets the Project's check command. The kind a Todo with no `Kind:` line takes stays a setting (`rup hum default-kind`) for a Project with no accepted type. `rup hum setup` starts it again. The user, not an Agent, changes hum's settings on the Project settings page.

## Make hum a Todo's owner

Assign the Todo to hum, with the `todo_assign` tool or the owner list on the Todo:

```json
{"id": 12, "owner": {"kind": "ext", "id": "ext:hum"}}
```

hum then runs each step. When it needs the user it posts a question on the Todo's thread and the user becomes owner; the user's answer hands the Todo back. Taking the Todo back stops hum's Agents.

## Run on GitHub CI

Do this once per repo, with the setting `Where it runs` on `GitHub CI`.

1. From the repo's root, run `rup ci setup`. It writes `.github/workflows/roundup-ci.yml`, with no schedule. Use `--secret <name>` to name a secret other than `CLAUDE_CODE_OAUTH_TOKEN`.
2. Commit that file and push it. Rerunning `rup ci setup` later bumps the pinned roundup commit.
3. Add the repo secret. CI signs Claude Code in only with a credential the repo holds as a secret. The user makes the token with `claude setup-token` and adds it, for example:

   ```sh
   gh secret set CLAUDE_CODE_OAUTH_TOKEN --repo <owner>/<repo>
   ```

   Never ask for the token's value in chat, and never write it into a file, a Todo or a comment.

The job log holds no Todo text and no Agent output; read a CI Agent's work on its Rail row in roundup.
