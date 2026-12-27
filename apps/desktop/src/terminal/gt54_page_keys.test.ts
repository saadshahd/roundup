import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { afterEach, expect, it, vi } from "vitest";
import { createXtermEmulators, type Emulator } from "./emulator";
import { createNativeGpuEmulators } from "./nativeEmulator";

const KEY_CODES = {
  Backspace: 8, Enter: 13, Escape: 27, PageUp: 33, PageDown: 34, End: 35, Home: 36,
  ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Insert: 45, Delete: 46,
  F1: 112, F2: 113, F3: 114, F4: 115, F5: 116, F6: 117, F7: 118, F8: 119, F9: 120, F10: 121, F11: 122, F12: 123,
};

const HELD: KeyboardEventInit[] = [
  {}, { shiftKey: true }, { altKey: true }, { ctrlKey: true }, { altKey: true, shiftKey: true }, { ctrlKey: true, shiftKey: true }, { ctrlKey: true, altKey: true },
];

const webgl = () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } });

const opened: Emulator[] = [];

const open = async (emulator: Emulator, keys: string) => {
  const host = document.createElement("div");
  const sent: string[] = [];

  opened.push(emulator);
  document.body.append(host);
  await emulator.ready;
  emulator.show(host, true);
  emulator.onInput((bytes) => sent.push(new TextDecoder().decode(bytes)));

  const target = host.querySelector<HTMLElement>(keys);

  if (!target) throw new Error(`expected ${keys}`);

  const press = (key: string, keyCode: number, held: KeyboardEventInit = {}): string[] => {
    const init = { key, keyCode, bubbles: true, cancelable: true, ...held };
    const down = new KeyboardEvent("keydown", init);

    target.dispatchEvent(down);

    if (!down.defaultPrevented && [...key].length === 1) target.dispatchEvent(new KeyboardEvent("keypress", { ...init, charCode: key.charCodeAt(0) }));

    target.dispatchEvent(new KeyboardEvent("keyup", init));

    return sent.splice(0);
  };

  return press;
};

const openBoth = async () => {
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));
  mockWindows("main");
  mockIPC(cmd => (cmd.endsWith("gpu_terminal_set_rect") ? { cols: 80, rows: 24 } : null), { shouldMockEvents: true });

  const xterm = createXtermEmulators(undefined, webgl)("t-xterm");
  const native = createNativeGpuEmulators()("t-native");

  return { xterm, native, xtermPress: await open(xterm, "textarea"), nativePress: await open(native, ".gpu-terminal-sentinel") };
};

afterEach(() => {
  for (const emulator of opened.splice(0)) emulator.dispose();

  clearMocks();
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

it("gt54_page_keys_send_what_xterm_sends_in_both_cursor_key_modes", async () => {
  const { xterm, native, xtermPress, nativePress } = await openBoth();

  const compare = () => {
    for (const [key, code] of Object.entries(KEY_CODES)) {
      for (const held of HELD) {
        if (key.startsWith("Page") && held.shiftKey) continue;

        expect({ key, held, sent: nativePress(key, code, held) }).toEqual({ key, held, sent: xtermPress(key, code, held) });
      }
    }

    for (const key of ["Backspace", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"] as const) {
      expect({ key, sent: nativePress(key, KEY_CODES[key], { metaKey: true }) }).toEqual({ key, sent: xtermPress(key, KEY_CODES[key], { metaKey: true }) });
    }
  };

  compare();
  await new Promise<void>(resolve => { xterm.write(new TextEncoder().encode("\x1b[?1h"), resolve); });
  await emit("gpu-terminal:frame", { terminalId: "t-native", cursorKeys: true });
  expect(nativePress("ArrowUp", KEY_CODES.ArrowUp)).toEqual(["\x1bOA"]);
  xtermPress("ArrowUp", KEY_CODES.ArrowUp);
  compare();
  native.reset();
  expect(nativePress("ArrowUp", KEY_CODES.ArrowUp)).toEqual(["\x1b[A"]);
});

it("gt54_an_option_character_is_typed_once", async () => {
  const { nativePress } = await openBoth();

  expect(nativePress("∫", 66, { altKey: true })).toEqual(["∫"]);
  expect(nativePress("a", 65)).toEqual(["a"]);
});
