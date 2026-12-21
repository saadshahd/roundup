# The Tauri door on main

Module: `apps/desktop/src/`

Scope: `apps/desktop/src/terminal/nativeEmulatorHarness.ts` and the two test files that import it, `nativeEmulator.test.tsx` and `gt27_reserved_chords.test.tsx`; `apps/desktop/vite.config.ts` only if the harness moves under a test-file name. Source: #11447, `check` run 50764031596, `web 5`.

## Checks on main

1. The door test: `apps/desktop/src/app/u1_calls_and_events.test.ts`, `u1_the_adapter_file_is_the_only_door_to_tauri`.
2. The seam rule: `scenarios/ui.md`, heading U1.

## Acceptance

**CI11447a the door test passes again, unweakened.** Given `nativeEmulatorHarness.ts` (added by GT23, imports `@tauri-apps/api/core` and `@tauri-apps/api/mocks`) is the one non-test file other than the adapter and `state/storage.ts` that names `@tauri-apps`, when the PR is built, then no file the door test collects, other than `app/tauri.ts` and `state/storage.ts` (`@tauri-apps/plugin-store` only), names `@tauri-apps`, and `u1_the_adapter_file_is_the_only_door_to_tauri` passes with its glob, its filter and its two `expect`s unchanged (`u1_the_adapter_file_is_the_only_door_to_tauri`).

**CI11447b the emulator tests keep their mock.** Given `setupMockIpc`, `mockRect`, `nextFrame` and `settle`, when the harness is moved or its Tauri mocks are reached through test-only code, then `nativeEmulator.test.tsx` and `gt27_reserved_chords.test.tsx` pass with the same assertions and the harness is not bundled into the App (the two named test files and `just ready`).
