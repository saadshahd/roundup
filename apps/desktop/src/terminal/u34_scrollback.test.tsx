import * as xtermModule from "@xterm/xterm";
import { Terminal } from "@xterm/xterm";
import { cleanup, screen } from "@solidjs/testing-library";
import { createMemo, createRoot, flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createXtermEmulators } from "./emulator";
import type { Emulator } from "./emulator";
import { connectFakeProject, fakeEmulators, mountPane, subscribed } from "./paneHarness";
import { createScreens } from "./screens";
import { workstream, info, node, terminal } from "../testing/nodes";

const write = (terminal: Terminal, data: string) => new Promise<void>((resolve) => terminal.write(data, resolve));

const writtenRealEmulator = async (): Promise<{ emulator: Emulator; terminal: Terminal }> => {
  const spy = vi.spyOn(xtermModule, "Terminal");
  const emulator = createXtermEmulators()("t-a");
  // SAFETY: the one Terminal the spy observed is the instance createXtermEmulators just constructed.
  const terminal = spy.mock.instances[0] as Terminal;

  spy.mockRestore();

  for (let line = 0; line < 50; line++) await write(terminal, `line ${line}\r\n`);

  return { emulator, terminal };
};

afterEach(cleanup);

describe("u34 bounded scrollback", () => {
  it("u34_the_real_emulator_retains_only_10_000_scrollback_lines", async () => {
    const { terminal } = await writtenRealEmulator();

    await write(terminal, "new line\r\n".repeat(10_100));

    expect(terminal.buffer.active.length).toBe(24 + 10_000);
  });

  it("u34_the_real_emulator_is_at_the_bottom_after_output", async () => {
    const { emulator } = await writtenRealEmulator();

    expect(emulator.isAtBottom()).toBe(true);
  });

  it("u34_scrolling_up_reports_not_at_the_bottom_and_fires_onScroll", async () => {
    const { emulator, terminal } = await writtenRealEmulator();
    let scrolls = 0;

    emulator.onScroll(() => {
      scrolls += 1;
    });
    terminal.scrollToTop();

    expect([emulator.isAtBottom(), scrolls]).toEqual([false, 1]);
  });

  it("u34_returning_to_the_bottom_reports_at_the_bottom_and_fires_onScroll_again", async () => {
    const { emulator, terminal } = await writtenRealEmulator();
    let scrolls = 0;

    emulator.onScroll(() => {
      scrolls += 1;
    });
    terminal.scrollToTop();
    emulator.scrollToBottom();

    expect([emulator.isAtBottom(), scrolls]).toEqual([true, 2]);
  });
});

describe("u34 screens keep the latest control hidden through the real emulator's own scroll events", () => {
  it("u34_output_landing_at_the_bottom_does_not_flip_atBottom_despite_many_scroll_events", async () => {
    const spy = vi.spyOn(xtermModule, "Terminal");
    const { connected } = await connectFakeProject([node("a")], [info("t-a")]);
    const screens = createScreens(connected, createXtermEmulators());

    screens.emulatorFor("t-a");

    // SAFETY: the one Terminal the spy observed is the instance createScreens just constructed for "t-a".
    const terminal = spy.mock.instances[0] as Terminal;

    spy.mockRestore();

    for (let line = 0; line < 50; line++) await write(terminal, `line ${line}\r\n`);

    expect(screens.isAtBottom("t-a")).toBe(true);
  });
});

describe("u34 isAtBottom creates the emulator on demand", () => {
  it("u34_isAtBottom_reports_the_bottom_for_an_unseen_terminal_without_making_an_emulator", async () => {
    const { connected } = await connectFakeProject([node("a")], [info("t-a")]);
    const { factory, made } = fakeEmulators();
    const screens = createScreens(connected, factory);

    const atBottom = screens.isAtBottom("t-a");

    expect([atBottom, made.size]).toEqual([true, 0]);
  });

  it("u34_isAtBottom_called_before_show_still_reacts_to_later_scrolling", async () => {
    const { connected } = await connectFakeProject([node("a")], [info("t-a")]);
    const { factory, made } = fakeEmulators();
    const screens = createScreens(connected, factory);

    const atBottom = createRoot(() => createMemo(() => screens.isAtBottom("t-a")));
    const first = atBottom();

    screens.show("t-a", document.createElement("div"));
    made.get("t-a")?.scroll(false);
    flush();

    expect([first, atBottom()]).toEqual([true, false]);
  });
});

describe("u34 screens creates the emulator on demand", () => {
  it("u34_returnToBottom_for_an_unseen_terminal_makes_no_emulator_and_does_not_throw", async () => {
    const { connected } = await connectFakeProject([node("a")], [info("t-a")]);
    const { factory, made } = fakeEmulators();
    const screens = createScreens(connected, factory);

    screens.returnToBottom("t-a");

    expect(made.size).toBe(0);
  });
});

describe("u34 the latest control", () => {
  it("u34_is_hidden_while_the_view_is_at_the_bottom", async () => {
    const { connected } = await mountPane([node("a")], [info("t-a")]);

    connected.rail.select("a");
    flush();

    expect(screen.queryByText("↓ Latest")).toBeNull();
  });

  it("u34_shows_once_the_user_scrolls_up", async () => {
    const { connected, emulators } = await mountPane([node("a")], [info("t-a")]);

    connected.rail.select("a");
    flush();
    emulators.get("t-a")?.scroll(false);
    flush();

    expect(screen.queryByText("↓ Latest")).not.toBeNull();
  });

  it("u34_a_selected_group_has_no_latest_control_and_creates_no_emulator", async () => {
    const { connected, emulators } = await mountPane([workstream("g")]);

    connected.rail.select("g");
    flush();

    expect([screen.queryByText("↓ Latest"), emulators.size]).toEqual([null, 0]);
  });

  it("u34_clicking_it_returns_to_the_newest_line_and_hides_it", async () => {
    const { connected, emulators } = await mountPane([node("a")], [info("t-a")]);

    connected.rail.select("a");
    flush();
    emulators.get("t-a")?.scroll(false);
    flush();
    screen.getByText("↓ Latest").click();
    flush();

    expect([emulators.get("t-a")?.scrollsToBottom, screen.queryByText("↓ Latest")]).toEqual([1, null]);
  });

  it("u34_typing_returns_to_the_newest_line_and_hides_it", async () => {
    const { connected, emulators } = await mountPane([terminal("a")], [info("t-a")]);

    connected.rail.select("a");
    flush();
    emulators.get("t-a")?.scroll(false);
    flush();
    emulators.get("t-a")?.type(Uint8Array.of(108));
    flush();

    expect([emulators.get("t-a")?.scrollsToBottom, screen.queryByText("↓ Latest")]).toEqual([1, null]);
  });

  it("u34_an_exited_terminal_does_not_scroll_on_input", async () => {
    const { connected, emulators } = await mountPane([terminal("a")], [info("t-a", { running: false, exit_code: 0 })]);

    connected.rail.select("a");
    flush();
    emulators.get("t-a")?.scroll(false);
    flush();
    emulators.get("t-a")?.type(Uint8Array.of(108));
    flush();

    expect([emulators.get("t-a")?.scrollsToBottom, screen.queryByText("↓ Latest") !== null]).toEqual([0, true]);
  });

  it("u34_after_the_daemon_exits_typing_does_not_scroll", async () => {
    const { connected, emulators } = await mountPane([terminal("a")], [info("t-a")], 0, () => ({ code: 0 }));

    connected.rail.select("a");
    flush();
    emulators.get("t-a")?.scroll(false);
    flush();
    emulators.get("t-a")?.type(Uint8Array.of(108));
    flush();

    expect([emulators.get("t-a")?.scrollsToBottom, screen.queryByText("↓ Latest") !== null]).toEqual([0, true]);
  });

  it("u34_output_while_scrolled_up_never_moves_the_view", async () => {
    const { app, connected, emulators } = await mountPane([node("a")], [info("t-a")]);

    connected.rail.select("a");
    flush();
    await subscribed(app, "t-a");
    emulators.get("t-a")?.scroll(false);
    flush();
    app.emitOutput("t-a", "more");
    flush();

    expect([emulators.get("t-a")?.scrollsToBottom, screen.queryByText("↓ Latest") !== null]).toEqual([0, true]);
  });
});
