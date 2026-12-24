import { clearMocks } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { createRoot, flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { CHORD_ROWS, chordsOf } from "../keys/chords";
import reservedKeys from "../keys/reservedKeys.json";
import { armLeader, endLeader, registerKeys, reservedKeysAt } from "../keys/registry";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { setupMockIpc } from "../testing/nativeEmulatorHarness";

afterEach(() => { endLeader(); clearMocks(); document.body.replaceChildren(); });

const run = () => {};

const none = { shift: false, control: false, option: false, command: false };

const option1 = { ...none, key: "Digit1", option: true };

const hostAt = () => {
  const host = document.createElement("div");

  document.body.append(host);
  host.getBoundingClientRect = () => ({ x: 0, y: 0, width: 800, height: 400, top: 0, left: 0, right: 800, bottom: 400, toJSON: () => ({}) });

  return host;
};

it("gt27_without_cmd_only_the_chords_the_app_always_takes_are_reserved", () => {
  const pane = hostAt();
  const elsewhere = hostAt();

  createRoot(dispose => {
    registerKeys({ kind: "app" }, [
      { chords: ["Alt+Digit1", "Control+Shift+KeyY", "Alt+Slash", "Shift+KeyA", "Escape"], run },
      { chords: ["Alt+ArrowUp"], when: () => false, run },
    ]);
    registerKeys({ kind: "region", element: () => elsewhere }, [{ chords: ["Alt+Digit2"], run }]);

    expect(reservedKeysAt(pane).chords).toEqual([option1, { ...none, key: "KeyY", shift: true, control: true }, { ...none, key: "Slash", option: true }]);
    dispose();
  });

  expect(reservedKeysAt(pane).chords).toEqual([]);
});

it("gt37_the_chords_of_the_pane_that_holds_the_terminal_are_reserved_as_bound", () => {
  const pane = hostAt();

  createRoot(dispose => {
    registerKeys({ kind: "region", element: () => pane }, [{ chords: ["Meta+KeyG", "Meta+[Shift]+="], when: () => true, run }]);

    expect(reservedKeysAt(pane).chords).toEqual([
      { ...none, key: "KeyG", command: true },
      { ...none, key: "=", command: true },
      { ...none, key: "=", command: true, shift: true },
    ]);
    dispose();
  });
});

it("gt37_every_catalogued_shortcut_is_reserved", () => {
  const chords = createRoot(dispose => {
    registerKeys({ kind: "app" }, CHORD_ROWS.map((row) => ({ chords: chordsOf(row), run })));
    const reserved = reservedKeysAt(document.body).chords;

    dispose();

    return reserved;
  });

  const withModifier = new Set(CHORD_ROWS.flatMap((row) => row.presses).filter((press) => /(?:meta|ctrl|alt)\+/.test(press)));

  expect(chords).toHaveLength(withModifier.size);
  expect(chords).toEqual(reservedKeys);
});

it("gt27_gt37_the_surface_gets_the_reserved_keys_at_attach_and_the_next_key_while_the_leader_waits", async () => {
  const { forCmd } = setupMockIpc();
  const sent = () => forCmd("gpu_terminal_set_reserved_keys").map(({ args }) => args);

  await createRoot(async dispose => {
    registerKeys({ kind: "app" }, [{ chords: ["Alt+Digit1"], run }]);

    const emulator = createNativeGpuEmulators()("t-27");

    await emulator.ready;
    emulator.show(hostAt(), true);
    await expect.poll(sent).toEqual([{ terminalId: "t-27", keys: { nextKey: false, chords: [option1] } }]);
    armLeader();
    flush();
    await expect.poll(() => sent().at(-1)).toEqual({ terminalId: "t-27", keys: { nextKey: true, chords: [option1] } });
    endLeader();
    flush();
    await expect.poll(() => sent().at(-1)).toEqual({ terminalId: "t-27", keys: { nextKey: false, chords: [option1] } });
    expect(sent()).toHaveLength(3);
    emulator.dispose();
    dispose();
  });
});

it("gt37_a_shortcut_from_the_surface_acts_once_while_held_and_without_dom_focus", async () => {
  setupMockIpc();
  const host = hostAt();
  const act = vi.fn();
  const press = { terminalId: "t-36", key: "g", code: "KeyG", shift: false, ctrl: false, alt: false, meta: true };

  await createRoot(async dispose => {
    registerKeys({ kind: "region", element: () => host }, [{ chords: ["Meta+KeyG"], run: (event) => { if (!event.repeat) act(); } }]);

    const emulator = createNativeGpuEmulators()("t-36");

    await emulator.ready;
    emulator.show(host, false);
    document.querySelector<HTMLElement>(":focus")?.blur();
    expect(document.activeElement).toBe(document.body);
    await emit("gpu-terminal:app-chord", { ...press, repeat: false });
    await emit("gpu-terminal:app-chord", { ...press, repeat: true });
    expect(act).toHaveBeenCalledTimes(1);
    emulator.dispose();
    dispose();
  });
});
