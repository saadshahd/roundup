import { cleanup, fireEvent } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { appSettings, saveAppSettings } from "../settings/preferences";
import { mountPane } from "../terminal/paneHarness";
import { agent, terminal, info } from "../testing/nodes";
import { createWriting, type Writing } from "../state/writing";
import { mountToasts, status } from "./toastFixture";

const key = (...values: number[]) => Uint8Array.from(values);

const A = 65;

const write = (writing: Writing, ...bytes: number[]) => {
  writing.typed(key(...bytes));
  flush();
};

const ENTER = 13;

const typing = (emulators: Map<string, { type(bytes: Uint8Array): void }>) => {
  const emulator = emulators.get("t-a");

  if (!emulator) throw new Error("no emulator t-a");

  return emulator;
};

const tree = () => [agent("a", "idle", "x", { name: "scout" }), agent("b", "idle", "x", { name: "mason" })];

const settle = async () => {
  await vi.advanceTimersByTimeAsync(0);
  await vi.advanceTimersToNextFrame();
};

const turnOn = (state: string, choices: { alert: boolean; sound: boolean; badge: boolean }) =>
  saveAppSettings({ stateAlerts: { ...appSettings().stateAlerts, [state]: choices } });

beforeEach(() => vi.useFakeTimers());

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  localStorage.clear();
});

describe("u8668a the user is writing from the first key to Enter, a switch or leaving", () => {
  it("u8668a_the_first_sent_key_starts_writing", async () => {
    const writing = createWriting(() => true);
    const { connected, emulators } = await mountPane([terminal("a")], [info("t-a")], 0, () => null, writing);

    connected.rail.select("a");
    flush();
    expect(writing.active()).toBe(false);
    typing(emulators).type(key(A));
    flush();
    expect(writing.active()).toBe(true);
  });

  it("u8668a_a_modifier_or_an_app_shortcut_does_not", () => {
    const writing = createWriting(() => true);

    writing.typed(key());
    flush();
    expect(writing.active()).toBe(false);
  });

  it("u8668a_enter_a_selection_change_or_going_away_ends_it", async () => {
    let front = true;
    const writing = createWriting(() => front);
    const { connected, emulators } = await mountPane([terminal("a")], [info("t-a")], 0, () => null, writing);

    connected.rail.select("a");
    flush();
    typing(emulators).type(key(A));
    flush();
    typing(emulators).type(key(ENTER));
    flush();
    expect(writing.active()).toBe(false);

    typing(emulators).type(key(A));
    flush();
    writing.switched();
    flush();
    expect(writing.active()).toBe(false);

    typing(emulators).type(key(A));
    flush();
    front = false;
    fireEvent(window, new Event("blur"));
    flush();
    expect(writing.active()).toBe(false);
  });
});

describe("u8668b while writing, alerts wait", () => {
  it("u8668b_no_toast_banner_or_sound_while_writing", async () => {
    const { app, sounds, toasts, writing } = await mountToasts(tree(), { front: false });

    await turnOn("done", { alert: true, sound: true, badge: false });
    write(writing, A);
    app.emit(status("a", "needs-you"));
    app.emit(status("b", "done"));
    await settle();

    expect(app.stateAlerts).toEqual([]);
    expect(sounds).toEqual([]);
    expect(toasts()).toEqual([]);
  });

  it("u8668b_rail_tab_menu_and_badge_change_at_once", async () => {
    const { app, connected, writing } = await mountToasts(tree(), { front: true });

    write(writing, A);
    app.emit(status("a", "needs-you"));
    await settle();

    expect(connected.rail.nodes.find(node => node.id === "a")).toMatchObject({ status: { kind: "needs-you" } });
  });
});

describe("u8668c held alerts come at once when writing ends", () => {
  it("u8668c_held_alerts_come_at_once_one_per_agent_for_the_current_state", async () => {
    const { app, toasts, writing } = await mountToasts(tree(), { front: true });

    write(writing, A);
    app.emit(status("a", "needs-you"));
    app.emit(status("a", "error"));
    app.emit(status("b", "needs-you"));
    await settle();
    expect(toasts()).toEqual([]);

    write(writing, ENTER);
    await settle();

    expect(toasts().map(toast => toast.textContent)).toEqual([expect.stringContaining("mason"), expect.stringContaining("scout")]);
    expect(toasts()).toHaveLength(2);
  });

  it("u8668c_a_turn_end_while_writing_raises_done_when_writing_ends", async () => {
    const { app, writing } = await mountToasts(tree(), { front: false });

    await turnOn("done", { alert: true, sound: true, badge: false });
    app.emit(status("a", "working"));
    app.emit(status("b", "working"));
    await settle();
    write(writing, A);
    app.emit(status("a", "idle"));
    await settle();
    expect(app.stateAlerts).toEqual([]);

    write(writing, ENTER);
    await settle();

    expect(app.stateAlerts).toHaveLength(1);
    expect(app.stateAlerts[0]).toMatchObject({ agent: "a" });
  });

  it("u8668c_a_quiet_current_state_raises_nothing", async () => {
    const { app, toasts, writing } = await mountToasts(tree(), { front: true });

    write(writing, A);
    app.emit(status("a", "needs-you"));
    app.emit(status("a", "working"));
    await settle();
    write(writing, ENTER);
    await settle();

    expect(toasts()).toEqual([]);
  });

  it("u8668c_the_five_second_limit_still_holds", async () => {
    const { app, writing } = await mountToasts(tree(), { front: false });

    app.emit(status("a", "needs-you"));
    await settle();
    app.emit(status("a", "working"));
    write(writing, A);
    app.emit(status("a", "needs-you"));
    await settle();
    write(writing, ENTER);
    await settle();

    expect(app.stateAlerts).toHaveLength(1);
  });

  it("u8668c_going_away_raises_a_banner", async () => {
    const { app, leaveWindow, writing } = await mountToasts(tree(), { front: true });

    write(writing, A);
    app.emit(status("a", "needs-you"));
    await settle();
    expect(app.stateAlerts).toEqual([]);

    leaveWindow();
    await settle();

    expect(app.stateAlerts).toEqual([{ agent: "a", title: "scout", body: "Needs you", alert: true, sound: false }]);
  });

  it("u8668c_native_attention_still_opens_the_requesting_terminal", async () => {
    const { app, toasts, connected, writing } = await mountToasts(tree(), { front: true, selected: "b" });

    write(writing, A);
    app.emit(status("a", "needs-you"));
    await settle();
    write(writing, ENTER);
    await settle();
    fireEvent.click(toasts().at(0) ?? document.body);
    await settle();

    expect(connected.rail.selected()).toBe("a");
  });
});
