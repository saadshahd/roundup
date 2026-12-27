import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { afterEach, beforeEach, expect, it } from "vitest";
import { createNativeGpuEmulators } from "./nativeEmulator";

beforeEach(() => {
  mockWindows("main");
  mockIPC((cmd) => cmd.endsWith("gpu_terminal_set_rect") ? { cols: 80, rows: 25 } : null, { shouldMockEvents: true });
});

afterEach(clearMocks);

const showTerminal = async () => {
  const host = document.createElement("div");
  const emulator = createNativeGpuEmulators()("t-1");

  document.body.append(host);
  await emulator.ready;
  emulator.show(host, true);
  await emit("gpu-terminal:rows", { terminalId: "t-1", height: 20, count: 25, cursor: 0 });

  const element = host.querySelector<HTMLElement>("[data-terminal='t-1']");
  const thumb = host.querySelector<HTMLElement>(".gpu-terminal-scrollbar");

  if (!element || !thumb) throw new Error("the native Terminal has no scrollbar");

  const scroll = (line: number | null, totalRows: number) =>
    emit("gpu-terminal:scroll", { terminalId: "t-1", isAtBottom: line === null, line, anchor: "", visibleRows: 25, totalRows });

  return { emulator, element, thumb, scroll };
};

it("gt73_a_scroll_shows_the_bar_where_xterm_places_it", async () => {
  const { emulator, element, thumb, scroll } = await showTerminal();

  expect(element.hasAttribute("data-scrollback")).toBe(false);

  const seen = [];

  for (const [line, total] of [[0, 100], [15, 100], [null, 100], [0, 5025], [2500, 5025]] as const) {
    await scroll(line, total);
    seen.push([thumb.style.height, thumb.style.top]);
  }

  expect(seen).toEqual([["125px", "0px"], ["125px", "75px"], ["125px", "375px"], ["20px", "0px"], ["20px", "240px"]]);
  expect(element.hasAttribute("data-scrollback")).toBe(true);
  expect(element.hasAttribute("data-scroll-active")).toBe(true);
  emulator.dispose();
});

it("gt73_a_restored_place_and_an_empty_history_show_no_bar", async () => {
  const { emulator, element, scroll } = await showTerminal();

  emulator.restoreScroll?.({ line: 15, anchor: "" });
  await scroll(15, 100);
  expect(element.hasAttribute("data-scroll-active")).toBe(false);
  await scroll(null, 25);
  expect(element.hasAttribute("data-scrollback")).toBe(false);
  expect(element.hasAttribute("data-scroll-active")).toBe(false);
  emulator.dispose();
});
