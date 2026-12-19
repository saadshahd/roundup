# wgpu backends per target

Work order: [#10846](https://github.com/saadshahd/roundup/issues/10846). Module: `crates/gpu-renderer`, `crates/gpu-terminal-engine`. This specification defines acceptance only; timings stay on the work Issue.

## Checks on main

1. wgpu dependency declarations: `crates/gpu-renderer/Cargo.toml`, `dependencies`; `crates/gpu-terminal-engine/Cargo.toml`, `dependencies`; `crates/native/Cargo.toml`, `dependencies` (`wgpu`, `metal` alone).
2. macOS packaging lanes: `.github/workflows/check.yml`, `jobs.bundle-build` and `jobs.mac-package`; `scenarios/ci-mac.md`, CI5458d.

## Acceptance

**CI10846a macOS compiles only the Metal backend.** Policy: given `cargo tree -e features -i wgpu --target aarch64-apple-darwin` on `main` with the change, when it lists the features enabled on `wgpu`, then `metal` is present and neither `vulkan` nor `dx12` is, for `gpu-renderer`, `gpu-terminal-engine` and `native`. `std` and `wgsl` stay enabled for the two GPU crates.

**CI10846b Linux and Windows keep their backends.** Policy: given the same command with `--target x86_64-unknown-linux-gnu` and `--target x86_64-pc-windows-msvc`, when it lists `wgpu` features, then Linux enables `vulkan` and Windows enables `dx12` and `vulkan` as before the change, each through a `[target.'cfg(...)'.dependencies]` table, not the shared `[dependencies]` table. No other dependency, version or feature changes.

**CI10846c the macOS packaging lanes get shorter.** Policy: given the first push-to-`main` `check` run holding the change, when `gh run view <id> --json jobs` reports `bundle-build` and `mac-package`, then each job's elapsed time is strictly below its time in run 33708 (50 min total), and both conclude `success`. Record the run URL, both durations and run 33708's on #10846. A skipped, cancelled or failed job supplies no observation.

**CI10846d the observation is recorded on #10846.** Policy: given the change is on `main` and #10846 carries no comment naming a `check` run URL for CI10846c, when the first push-to-`main` `check` run holding the change finishes with `bundle-build` and `mac-package` both `success`, then a comment on #10846 holds that run's URL, both elapsed times and run 33708's, and says whether each is shorter; when either job was skipped, cancelled or failed, the comment waits for the next push-to-`main` run in which both succeed; when a recorded job is not shorter, the comment says so and a new `loop:work` Issue names the lane and the gap.
