# Pinned moo.md plugins (Q11, AY6)

Source: https://github.com/saadshahd/moo.md. `pin.rs` holds the pinned commit, the
file count and each plugin's version; `pack.py` writes it.

`moo.json.gz` contains every tracked file
under those seven directories, moo's native OpenCode plugin (`opencode/` and the root
`package.json`) and the upstream MIT LICENSE. Tests are
retained too. Every entry preserves its source bytes (text as itself, any other file,
such as a picture, as base64) and Git executable mode, and records its Git blob and SHA-256. `inventory.tsv` exposes those records
without decompressing the archive. `moo.sha256` pins the complete archive.

Update to moo.md main, or reproduce a commit, without trusting working-tree edits:

```sh
python3 crates/agents/assets/plugins/pack.py
python3 crates/agents/assets/plugins/pack.py --source /path/to/moo.md --commit <commit>
```

The script reads Git objects of one commit. JSON uses sorted Git paths and compact
UTF-8 encoding; gzip uses level 9 and mtime 0, so one machine packs one commit to
identical bytes. The `moo-update` workflow runs it daily and opens a PR when
moo.md main has moved, and arms auto-merge only when the real Claude loader passes (Q13).
Neither this script nor Git nor a network fetch is used during delivery.

```text
materialize(roundup Project data)
  verify embedded archive and each source asset
  write private directory, verify complete inventory
  Plugins.runtime(selected Claude executable)       # once at runtime selection
    Claude plugin test: actual TypeScript loader
    import claude-code.update + both registration functions and local modules
  Runtime.command(Plugins)                          # each launch
    recheck every asset; configure all three --plugin-dir paths and function flag
```

Keep Plugins alive for the Agent's lifetime; dropping it deletes its private
directory. Supply roundup's Project data directory, never the Project/worktree.
No Project path enters the interface. Delivery does not read or modify user
settings, CLAUDE.md or .claude. A separate probe directory is removed after probing. It holds byte-identical runtime
copies and one roundup test; upstream test files remain in the delivered bundle but
are excluded from this focused compatibility probe.
A corrupt, missing, additional or symlinked asset rejects the entire bundle.

`Runtime.command` sets `CLAUDE_CODE_PLUGIN_DIR_WATCH=0`: roundup delivers pinned
plugins, while Claude's directory-development mode writes generated TypeScript
declarations and tsconfig files into their roots. Those unpinned files would
correctly fail the next launch's exact inventory check. The setting is present in
the pinned Claude Code 2.1.300 loader; its real-session regressions in
`crates/rup/tests/door_actions.rs` cover starting another Door and Agent after a
completed turn. Keep inventory verification exact rather than allowing generated
paths or deleting unexpected files, which could hide tampering. Fresh copies per
launch would add lifetime/storage handling and conceal changes to prior copies.

`CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1` is mandatory. The vendor runtime supplies
`claude-code` and `claude-code/testing`; these must not be replaced by an npm stub.
hope's slop.tsx imports update and its judge.sh executes sh/git/claude (the
judgement itself uses the user's logged-in Claude). hunch's hooks/index.tsx
registers each hunch hook module on its event. All are pinned.
The `runtime.test.ts.in` template runs only inside Claude's loader; its built-in
imports are not workspace packages. No npm install or startup dependency fetch is required. Future runtime versions
must pass the loader probe; a zero exit without the named passing test is rejected.

#1521 must consume Runtime.command, keep the bundle alive, cache the verified
runtime outside cold start, and own launch/resume/clear wiring and loaded-plugin
inventories for both roles. This prerequisite changes no Agent launch or Brief.
The probe proves import and registration, not model behaviour or a loaded-Agent
inventory. It needs no model request, login, personal profile or user Project.

## Recorded observer

Linux, Claude Code 2.1.296, 2026-10-13:

```sh
ROUNDUP_CLAUDE=/home/runner/.local/bin/claude \
  cargo test -p agents --test plugins q11_real -- --ignored --nocapture
```

Pass: actual vendor TypeScript loader imported pinned hope/hooks/index.tsx (including
`update`) and hunch/hooks/index.tsx with its local modules, and registered the
required events. The returned command has exactly three plugin-directory pairs
and function hooks enabled. Unsupported/no-op runtime tests fail actionably.

Full upstream hope tests on this runtime: 30 pass, 1 fails because its test's
prompt.fill hook returns no `{ isFilled }`. The pinned files are unchanged. This
is not a loader failure or a claim that upstream behaviour tests pass; the Q11
probe isolates import/registration compatibility and makes no model request.

Offline checks: all 158 source bytes compare equal to their pinned Git objects;
regeneration produces identical archive, digest and inventory. Q11's six ordinary
packaging tests pass; cold materialization measured 106.8 ms in the debug observer,
below 300 ms. The real-runtime observer is explicit because CI need not install
Claude. Q1/Q6's existing body/checksum tests remain untouched.

`just perf` measured Daemon cold start at 37.216 ms on the implementation and
37.447 ms on unmodified main `9bfe7fb9`; both are below 300 ms. Both commands exit
1 on the same five existing baseline comparisons (ping, Rail-40, RSS, Terminal
write and write-to-output). Every implementation metric is within 10% of that
same-host main observation. `performance.json` retains both eleven-Daemon reports,
full host identity, build/workload settings and binary hashes. This is a diagnostic
comparison, not R16 calibration; no baseline, threshold or allowance was changed.
