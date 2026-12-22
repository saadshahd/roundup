import type { InvokeArgs } from "@tauri-apps/api/core";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { vi } from "vitest";

type RecordedCall = { cmd: string; args: InvokeArgs | undefined };

type MockIpcResponse = void | null | boolean | string | { cols: number; rows: number } | Promise<void>;

export const setupMockIpc = (override?: (cmd: string, args: InvokeArgs | undefined) => MockIpcResponse | undefined) => {
  const calls: RecordedCall[] = [];
  let currentSelection = "selected text";

  mockWindows("main");
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });

    if (override) {
      const overridden = override(cmd, args);

      if (overridden !== undefined) return overridden;
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_find") return true;

    if (cmd === "plugin:gpu-terminal|gpu_terminal_set_rect") {
      // SAFETY: the emulator always invokes set_rect with a rect argument; the mock reads its size.
      const rect = (args as { rect: { width: number; height: number } }).rect;

      return { cols: Math.max(2, Math.floor(rect.width / 10)), rows: Math.max(1, Math.floor(rect.height / 20)) };
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_selection") return currentSelection;

    if (cmd === "plugin:gpu-terminal|gpu_terminal_serialize") return { cols: 80, rows: 24, data: "hello\r\n" };

    if (cmd === "plugin:gpu-terminal|gpu_terminal_turns") {
      return [{ first: 0, last: 2, exit: 0, cwd: "/tmp", command: "ls" }];
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_select_turn") {
      currentSelection = "$ ls\nout";

      return currentSelection;
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_play_lines") {
      return [{ row: 1, column: 2, span: 1, command: "just check" }];
    }

    if (cmd === "plugin:gpu-terminal|gpu_terminal_scroll_place") {
      return { line: 12, anchor: "cmd" };
    }

    return null;
  }, { shouldMockEvents: true });

  return {
    calls,
    forCmd: (name: string) => calls.filter(call => call.cmd === `plugin:gpu-terminal|${name}`),
  };
};

export const mockRect = (element: HTMLElement, rect: { x: number; y: number; width: number; height: number }) => {
  vi.spyOn(element, "getBoundingClientRect").mockReturnValue({
    ...rect,
    top: rect.y,
    left: rect.x,
    right: rect.x + rect.width,
    bottom: rect.y + rect.height,
    toJSON: () => rect,
  });
};

export const nextFrame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));

export const settle = () => new Promise<void>(resolve => setTimeout(resolve, 0));
