import { afterEach, expect, it, vi } from "vitest";
import { Terminal } from "@xterm/xterm";
import { attachLinkGestures, LINK_REST_MS, type LinkProbe } from "./linkGestures";
import { createPathCheck } from "./pathCheck";
import type { Printed } from "./links";

afterEach(() => vi.useRealTimers());

const mount = async (exists: boolean) => {
  const terminal = new Terminal({ cols: 40, rows: 5, allowProposedApi: true });
  await new Promise<void>(resolve => terminal.write("see src/plan.ts now", resolve));
  let render = () => {};

  const onRender = (listener: () => void) => {
    render = listener;

    return { dispose: () => {} };
  };

  Object.defineProperty(terminal, "onRender", { value: onRender });
  const host = document.createElement("div");
  const screen = document.createElement("div");
  screen.className = "xterm-screen";
  screen.getBoundingClientRect = () => ({ left: 0, top: 0, width: 400, height: 100, right: 400, bottom: 100, x: 0, y: 0, toJSON: () => ({}) });
  host.append(screen);
  document.body.append(host);
  const asked: string[][] = [];

  const check = createPathCheck(async homes => {
    asked.push(homes);

    return exists ? homes[0] ?? null : null;
  });

  const probe: LinkProbe = {
    kept: printed => printed.kind === "path" ? check.kept(printed, ["/w"]) : true,
    ask: printed => printed.kind === "path" ? check.ask(printed, ["/w"]) : Promise.resolve(true),
  };

  const opened: Printed[] = [];
  const stop = attachLinkGestures(terminal, host, printed => opened.push(printed), () => probe);
  const reads = vi.spyOn(terminal.buffer, "active", "get");
  const hover = () => host.dispatchEvent(new MouseEvent("mousemove", { clientX: 70, clientY: 5 }));
  const underlined = () => host.ownerDocument.querySelectorAll(".target-underline").length;

  return { render: () => render(), asked, reads, hover, underlined, opened, stop };
};

it("pth1a_a_terminal_render_asks_nothing", async () => {
  const m = await mount(true);
  vi.useFakeTimers();
  m.reads.mockClear();

  for (let i = 0; i < 100; i++) m.render();

  vi.advanceTimersByTime(LINK_REST_MS * 2);
  expect(m.reads).not.toHaveBeenCalled();
  expect(m.asked).toEqual([]);

  m.hover();
  await vi.advanceTimersByTimeAsync(0);
  expect(m.asked).toHaveLength(1);
  expect(m.underlined()).toBe(1);

  m.render();
  m.render();
  await vi.advanceTimersByTimeAsync(LINK_REST_MS * 2);
  expect(m.asked).toHaveLength(1);
  m.stop();
});

it("pth1a_a_missing_path_in_a_terminal_has_no_underline", async () => {
  const m = await mount(false);
  m.hover();
  await vi.waitFor(() => expect(m.asked).toHaveLength(1));
  expect(m.underlined()).toBe(0);
  m.stop();
});
