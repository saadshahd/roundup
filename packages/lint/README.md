# T3797a lint boundaries

`just lint-rust` runs the repo-wide tracked-file cap, ast-grep, typos and Ruff through `lint-repo`, then `cargo deny check` and machete. `just lint-web` runs madge and the existing web checks, with no repo-wide scan. See [command callers](../../docs/lint-callers.md) for the full inventory. `check.yml` runs the real-tool fixtures in the existing Chromium lane, whose result is required by `check`. The existing `pre` jobs invoke these recipes without a hook or workflow change.

```text
real tools → current inventory = exact recorded debt
                            debt ⊆ merge-base inventory
```

Run `pnpm --filter lint-boundaries test:boundaries` for the isolated observers. `scan.py <section> --record` prints observations; it cannot authorize an exception. Normal scans reject added identities, increased counts/ceilings and stale entries. Remove repaired entries; lower an oversized file's ceiling to its actual newline count. Every remaining exception is printed, including its reason. Exit 0 means clean or exact debt, 1 means a policy violation, and 2 means an incomplete scan, tool/input/configuration failure. Native statuses are interpreted only with complete structured diagnostics.

`debt.json` records full matched source, occurrence ordinal and diagnostic detail; location is informational, so an unrelated line insertion does not create an exception. Duplicate crates use exact name/version pairs; advisories use exact RustSec id/name/version triples. There is no wildcard, word, file or subtree suppression. typos excludes only its generated exception inventory, which contains the rejected spellings themselves, and otherwise uses normal binary/ignore behavior. AST scans use tracked Rust/TS/TSX files, including tests. Git attributes, binary detection, paths, lockfile names and first-five-line headers implement the size hook's existing `generated()` predicate against the current tree. The hook remains untouched.

The first rollout independently scans the unchanged merge base when that revision has no inventory. Subsequent scans read the merge base's inventory directly. A move, tool update or re-record cannot add an identity. The cycle checker has no exemptions: its final inventory is empty. It includes type edges, checks parser diagnostics, and treats unresolved local source imports as scan failures.

## Initial evidence

Implementation base: `dc5a41f1e` (all-platform graph, all Cargo features).

| Inventory | Exact entries |
| --- | ---: |
| Oversized tracked files, every extension | 30 |
| Sleep-loop calls (DOM cloning/style overrides: zero) | 146 |
| typos diagnostics (binary notices excluded) | 164 |
| Ruff E4,E7,E9,F in frozen loop Python | 8 |
| Duplicate crate versions across 48 crate names | 112 |
| RustSec advisory/crate/version triples | 3 |
| Type-containing cycles before / after | 5 / 0 |

Each first-run recipe rechecks this inventory against the actual unmodified base; this table is descriptive, not trusted input. On b2d337467, three cached samples including pnpm startup on this shared runner: madge 26.264/23.261/24.903 s, exit 1 with all five cycles; fallow 1.908/2.247/2.039 s, exit 0 with none. These samples ran alongside the related App suite; they establish type-edge coverage, not isolated performance. The extra TypeScript parse check ensures an invalid source never looks acyclic.

The five chains in the scenario all disappear by typing the Rail draft adapter from its existing `draftStorage` holder instead of the connected Project composition. Callers and runtime expressions stay the same.

## SPDX and advisory policy

`deny.toml` allows MIT, Apache-2.0 (including LLVM-exception), BSD-2-Clause, BSD-3-Clause, ISC, Unicode-3.0, Zlib, CC0-1.0, MPL-2.0, BSL-1.0, Unlicense and CDLA-Permissive-2.0. These cover permissive dependencies, public-domain grants, MPL's file-level terms, compiler support and the WebPKI root certificate data. Other expressions and unlicensed crates fail. A licence is accepted only when its SPDX expression satisfies this list; neither licence nor advisory checking is disabled.

The initial advisory exceptions are `RUSTSEC-2024-0429` / glib 0.18.5 (GTK through Tauri), `RUSTSEC-2024-0370` / proc-macro-error 1.0.4 (GTK macros through Tauri), and `RUSTSEC-2026-0386` / tokio 1.53.1 (workspace async runtime). Exact chains are in the inventory. Retaining these versions establishes the existing debt without an unrelated runtime update. A different version or advisory fails; fixing an advisory requires removing its stale entry. cargo-deny emits its native diagnostics without `skip`, `skip-tree` or advisory `ignore`; the inventory adapter normalizes only exact recorded identities and keeps both unmaintained and unsound advisory scopes at `all`.

## Reuse

Installed fallow remains responsible for dead code and duplicates. Its architecture command misses type-only imports. Installed TypeScript supplies parsing, but no cycle gate. [Madge 8.0.0](https://github.com/pahen/madge/releases/tag/v8.0.0) supplies the graph and cycle algorithm; its separate workspace pins TypeScript 5.9.3 because the App's TypeScript 7 package has no compiler JS interface. The App's compiler and the existing security overrides remain intact. [Dependency-cruiser 18.7.0](https://github.com/sverweij/dependency-cruiser/releases) is maintained and capable, but its published package is 1,048,461 unpacked bytes versus madge 8's 105,058; the narrower cycle tool was selected. No graph algorithm is handwritten.

[ast-grep 0.51.0](https://github.com/ast-grep/ast-grep/releases/tag/0.51.0) (2026-10-15) supplies Rust/TS parsers and matching. Existing oxlint and stylelint cannot inspect Rust loops; stylelint cannot inspect TS literals. Installed stylelint already brings [mdn-data](https://github.com/mdn/data/releases); pinning 2.27.1 directly provides maintained CSS property names, so ordinary prose is not mistaken for a declaration. Fallow's `mdn-data` entry documents consumption through Python, which its JS import graph cannot see. This is a used tool dependency, not an orphan.

[cargo-deny 0.20.2](https://github.com/EmbarkStudios/cargo-deny/releases/tag/0.20.2) (2026-07-09), [Ruff 0.17.2](https://github.com/astral-sh/ruff/releases/tag/0.17.2) (2026-10-22), and [typos 1.51.1](https://github.com/crate-ci/typos/releases/tag/v1.51.1) (2026-10-06) provide their respective analyses. `releases.json` pins release URLs and SHA-256 checksums for Linux/macOS on both architectures. Recipe setup installs into ignored local directories, without global installs.

For the inventory adapter, [reviewdog](https://github.com/reviewdog/reviewdog/releases) and [diff-cover/diff-quality](https://github.com/Bachmann1234/diff_cover/releases) were considered. reviewdog v0.21.2 shipped 2026-09-18 and diff-cover v10.6.0 shipped 2026-09-22. Both are maintained diff-based reporters; neither enforces stale exact-occurrence removal, ceiling shrinkage, or exception-file subset checks against a merge base. Tool-native file/rule/word ignores also lack those capabilities. Python's standard JSON/subprocess/temporary-directory facilities and Git's tracking/attributes/worktree plumbing implement only that missing ratchet, without a second parser or dead-code checker.

## Function size (oxlint)

`complexity.oxlintrc.json` measures every production function under `apps/desktop/src` (tests, `testing/` and `perf/` left out) with oxlint `complexity` (above 15), `max-lines-per-function` (above 150, blank and comment lines skipped) and `eslint-plugin-sonarjs` 4.2.2 `cognitive-complexity` (above 15), and `scan.py oxlint` reads it beside the Solid findings. A function above a threshold is an `oxlint` debt row whose identity is rule, path, its first source line and occurrence; its `ceiling` is the measured value. A new function fails, a recorded one that grows fails, and one that shrinks must record its lower value. A rule the merge base holds no row of is exempt from the merge-base subset check once, in the PR that first records it. Reuse: [eslint-plugin-sonarjs](https://github.com/SonarSource/SonarJS) 4.2.2 (LGPL-3.0, a dev dependency the App never ships) supplies cognitive complexity; oxlint's native rules supply the other two.

## Comments (T9440a)

`scan.py comments` bans every comment. Each file's `comments` debt row holds its `ceiling`: the lines its comments sit on, doc comments included. A new comment in a file fails; a file below its ceiling must lower it; a file at zero drops its row; a file with no row has ceiling zero. `scan.py comments --measure` prints the lines deleting them all sheds by module folder (a line holding code and a trailing comment sheds none), and `scan.py comments --list <folder>` prints each comment in a folder. The `delete-comment` skill sweeps one folder.

Covered, by ast-grep 0.51.0: `.rs`, `.ts`, `.tsx`, `.js`, `.mjs`, `.py`, `.sh`, `.css`, `.yml`, `.yaml`. Covered by a whole-line scan, because ast-grep has no parser for them: `.toml`, `.just` and `justfile` (lines starting with `#`, except `#!` and `#:schema`), and `.sql` outside `migrations/` (lines starting with `--`; sqlx checksums migrations, so they stay exempt). A trailing comment in those files is not counted. Not covered: `.html`. Outside the ban: `vendor/`, `spikes/`, `patches/`, `packages/contracts/generated/` and any file the size guard's `generated()` predicate names (`@generated` or `Code generated … DO NOT EDIT` in its first five lines).

A comment a tool reads is no comment. The allowlist is `DIRECTIVES` in `comments.py`:

| Comment | Read by |
| --- | --- |
| `#!` on a file's first line | the kernel |
| `// SAFETY: …` (Rust, TS, TSX, JS), and the `//` lines directly below it | clippy `undocumented_unsafe_blocks` (`crates/native`); anti-slop `require-safety-comment-for-type-assertion` |
| `// listener-owner: …`, and the `//` lines directly below it | anti-slop `no-raw-listener` |
| `/** @prose */` | `apps/desktop/scripts/copy/guard.mjs` |
| `@ts-expect-error`, `@ts-ignore`, `@ts-nocheck`, `@ts-check`, `/// <reference` | TypeScript |
| `eslint-disable`, `eslint-enable`, `oxlint-disable`, `oxlint-enable`, `biome-ignore`, `prettier-ignore` | the linters and formatters |
| `/* @refresh */`, `@jsx…`, `@vitest-environment`, `@vite-ignore`, `webpackIgnore`, `c8 ignore`, `istanbul ignore`, `v8 ignore` | Solid, Vite, Vitest, coverage |
| `# noqa`, `# type:`, `# pyright:`, `# pragma:`, `# fmt:`, `# ruff:`, `# mypy:`, `# pylint:`, `# isort:`, `# -*-` | Ruff and the Python tools |
| `# shellcheck …`, `# shfmt …` | ShellCheck, shfmt |
| `/* stylelint-disable … */`, `/* stylelint-enable … */`, `/* prettier-ignore */` | stylelint, Prettier |
| `# yaml-language-server …`, `# yamllint …` | the YAML language server, yamllint |

A directive some tool reads that is missing here goes in `DIRECTIVES`, named in this table, in the PR that needs it. The doc-comment test is `DOC` in `comments.py`.

Reuse: [ast-grep 0.51.0](https://github.com/ast-grep/ast-grep/releases/tag/0.51.0) is installed and already parses Rust and TS for the `ast` section; its tree-sitter grammars supply Rust, TypeScript, TSX, JavaScript, Python, Bash, CSS and YAML comment nodes. Python's `tokenize` parses only Python, and no other installed tool lists comments across these languages. Oxlint and stylelint have no ban on every comment, only per-language rules (eslint `no-warning-comments`, `no-inline-comments` and stylelint `comment-*` match text or position, not existence, and cannot cover Rust). The ratchet is the existing `compare` of `scan.py`.
