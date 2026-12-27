import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { afterEach, expect, it, vi } from "vitest";
import type { LinkProbe } from "./linkGestures";
import type { Printed } from "./links";
import { createNativeGpuEmulators } from "./nativeEmulator";

const segments = [{ row: 0, startCol: 0, endCol: 8 }];

const missing: Printed = { kind: "path", path: "gone.ts", line: null };

const present: Printed = { kind: "path", path: "here.ts", line: null };

const mount = async (id: string, answers: Map<Printed, boolean>) => {
  mockWindows("main");
  mockIPC(cmd => (cmd.endsWith("gpu_terminal_set_rect") ? { cols: 80, rows: 24 } : null), { shouldMockEvents: true });

  const kept = new Map<string, boolean>();
  const pathOf = (printed: Printed) => printed.kind === "path" ? printed.path : printed.url;

  const probe: LinkProbe = {
    kept: printed => kept.get(pathOf(printed)),
    ask: vi.fn(async (printed: Printed) => {
      const exists = [...answers].some(([known, there]) => there && pathOf(known) === pathOf(printed));

      kept.set(pathOf(printed), exists);

      return exists;
    }),
  };

  const host = document.createElement("div");

  document.body.append(host);

  const emulator = createNativeGpuEmulators()(id);
  const opened: Printed[] = [];

  await emulator.ready;
  emulator.onLink(printed => opened.push(printed), probe);
  emulator.show(host, true);

  const hover = async (printed: Printed | null) => {
    await emit("gpu-terminal:hover", { terminalId: id, segments: printed && segments, printed });
  };

  const marks = () => host.querySelectorAll(".target-underline").length;

  return { emulator, hover, marks, opened, probe };
};

afterEach(() => {
  clearMocks();
  document.body.replaceChildren();
});

it("gt57_only_a_path_that_exists_is_underlined_and_opened", async () => {
  const { emulator, hover, marks, opened, probe } = await mount("t-paths", new Map([[missing, false], [present, true]]));

  await hover(missing);
  expect(marks()).toBe(0);
  await vi.waitFor(() => expect(probe.kept(missing)).toBe(false));
  expect(marks()).toBe(0);

  await hover(present);
  await vi.waitFor(() => expect(marks()).toBe(1));

  await hover({ kind: "url", url: "https://example.com" });
  expect(marks()).toBe(1);
  expect(probe.ask).toHaveBeenCalledTimes(2);

  await emit("gpu-terminal:link", { terminalId: "t-paths", ...missing });
  await emit("gpu-terminal:link", { terminalId: "t-paths", ...present });
  expect(opened).toEqual([present]);
  emulator.dispose();
});

it("gt57_an_answer_that_comes_after_the_pointer_left_underlines_nothing", async () => {
  const { emulator, hover, marks, probe } = await mount("t-late", new Map([[present, true]]));

  let answer = () => {};

  vi.mocked(probe.ask).mockImplementation(() => new Promise(resolve => { answer = () => resolve(true); }));
  probe.kept = () => undefined;
  await hover(present);
  await hover(null);
  probe.kept = () => true;
  answer();
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(marks()).toBe(0);
  emulator.dispose();
});
