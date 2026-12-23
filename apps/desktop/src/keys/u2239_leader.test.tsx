import { makeEventListener } from "@solid-primitives/event-listener";
import { chooseFooter } from "../rail/railFixture";
import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, describe, expect, it, vi, onTestFinished } from "vitest";
import { openTabs, projectTabs, rowSelected, tab } from "../header/stripFixture";
import { agent } from "../testing/nodes";
import { callsTo } from "../terminal/paneHarness";
import { RpcError } from "../app/seam";
import { createLeader } from "./Leader";
import { CHORD_ROWS, LEADER } from "./chords";
import { leaderArmed, registerKeys } from "./registry";
import { connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { notices } from "../testing/notices";

afterEach(() => {
  vi.useRealTimers();
  cleanup();
});

const key = (code: string, init: KeyboardEventInit = {}, target: EventTarget = document.body): KeyboardEvent => {
  const press = new KeyboardEvent("keydown", { code, key: code.replace(/^Key/, "").toLowerCase(), bubbles: true, cancelable: true, ...init });

  target.dispatchEvent(press);
  flush();

  return press;
};

const arm = (): KeyboardEvent => key("KeyK", { metaKey: true });

const open = () => openTabs({ api: [agent("a1", "needs-you", "x"), agent("a2", "idle", "x")], web: [agent("w1", "needs-you", "x")] });

const active = (): string | undefined => projectTabs().find((entry) => entry.getAttribute("aria-selected") === "true")?.textContent?.replace(/[⊗◉]/, "");

const shelf = (): string | undefined => document.querySelector<HTMLElement>(".window")?.dataset["shelf"];

describe("u2239 the leader takes the next key", () => {
  it("u2239_each_leader_key_runs_its_action_once", async () => {
    await open();

    expect(arm().defaultPrevented).toBe(true);
    expect(leaderArmed()).toBe(true);
    key("KeyK");
    await waitFor(() => expect(document.querySelector(".switcher input")).not.toBeNull());
    key("Escape", {}, document.querySelector(".switcher input")!);
    await waitFor(() => expect(document.querySelector(".switcher input")).toBeNull());

    const before = shelf();

    arm();
    key("KeyB");
    await waitFor(() => expect(shelf()).not.toBe(before));

    const kept = key("KeyB", { repeat: true });

    expect(kept.defaultPrevented).toBe(true);
    expect(shelf()).not.toBe(before);
  });

  it("u2239_the_leader_waits_without_a_timeout", async () => {
    await open();
    vi.useFakeTimers();
    arm();
    vi.advanceTimersByTime(60 * 60 * 1000);
    expect(leaderArmed()).toBe(true);
  });

  it("nj4_leader_j_and_shift_j_are_unbound_keys", async () => {
    const { app } = await open();
    const terminal = document.body.appendChild(document.createElement("textarea"));

    terminal.focus();

    for (const init of [{}, { shiftKey: true }]) {
      arm();
      expect(key("KeyJ", init, terminal).defaultPrevented).toBe(true);
      expect(leaderArmed()).toBe(false);
    }

    expect(callsTo(app.of("/Users/me/web"), "terminal.write")).toEqual([]);
    expect(rowSelected("w1")).not.toBe("true");
    expect(rowSelected("a1")).not.toBe("true");
  });

  it("nj4_ctrl_cmd_j_reaches_a_focused_terminal_and_runs_nothing", async () => {
    await open();
    const terminal = document.body.appendChild(document.createElement("textarea"));

    terminal.className = "xterm-helper-textarea";
    terminal.focus();

    expect(key("KeyJ", { ctrlKey: true, metaKey: true }, terminal).defaultPrevented).toBe(false);
    expect(rowSelected("a1")).not.toBe("true");
    expect(rowSelected("w1")).not.toBe("true");
  });

  it("nj4_help_lists_neither_chord_nor_leader_key", () => {
    expect(CHORD_ROWS.some((row) => row.presses.includes("ctrl+meta+KeyJ"))).toBe(false);
    expect(Object.values(LEADER).some((row) => row.keys === "J" || row.keys === "⇧J")).toBe(false);
  });

  it("u2239_escape_and_an_unbound_key_end_the_wait_and_reach_nothing", async () => {
    const { app } = await open();

    const terminal = document.body.appendChild(document.createElement("textarea"));
    const reached: KeyboardEvent[] = [];

    onTestFinished(makeEventListener(terminal, "keydown", (press) => reached.push(press)));
    terminal.focus();

    const calls = app.of("/Users/me/web").calls.length;
    const beforeShelf = shelf();

    for (const [code, init] of [["Escape", {}], ["KeyJ", { metaKey: true }], ["KeyJ", { altKey: true }], ["KeyJ", { ctrlKey: true }], ["Enter", {}], ["Tab", {}], ["Digit1", {}], ["KeyX", {}], ["KeyS", {}]] as const) {
      arm();
      expect(key(code, init, terminal).defaultPrevented).toBe(true);
      expect(leaderArmed()).toBe(false);
      expect(shelf()).toBe(beforeShelf);
    }

    expect(reached).toEqual([]);
    expect(callsTo(app.of("/Users/me/web"), "terminal.write")).toEqual([]);
    expect(app.of("/Users/me/web").calls.length).toBe(calls);

    expect(key("KeyJ", {}, terminal).defaultPrevented).toBe(false);
    expect(reached).toHaveLength(1);
  });

  it("u2239_a_modifier_alone_keeps_the_wait", async () => {
    await open();
    arm();
    key("ShiftLeft", { key: "Shift", shiftKey: true });
    key("MetaLeft", { key: "Meta", metaKey: true });
    expect(leaderArmed()).toBe(true);
    key("KeyX");
    expect(leaderArmed()).toBe(false);
  });

  it("u2239_pointer_press_project_switch_and_modal_end_the_wait", async () => {
    await open();
    arm();
    fireEvent.pointerDown(document.body);
    flush();
    expect(leaderArmed()).toBe(false);

    arm();
    fireEvent.click(tab("api"));
    await waitFor(() => expect(active()).toBe("api"));
    expect(leaderArmed()).toBe(false);

    cleanup();

    const [modal, setModal] = createSignal(false);
    const connected = await connectProject(createFakeApp(), { name: "p", path: "/p" }, () => false, () => 0, () => null);

    render(() => {
      registerKeys({ kind: "layer", element: () => undefined, active: modal, modal: true }, []);
      createLeader(connected);

      return null;
    });
    arm();
    expect(leaderArmed()).toBe(true);
    setModal(true);
    flush();
    expect(leaderArmed()).toBe(false);
    arm();
    expect(leaderArmed()).toBe(false);
  });

  it("u2240_the_panel_keeps_focus_and_the_failure", async () => {
    const { app } = await open();
    const failure = new RpcError(-32003, "Leader observer rejected send: complete failure remains visible");

    app.of("/Users/me/web").handlers["rail.createWorkstream"] = () => { throw failure; };

    await chooseFooter("Workstream");
    await waitFor(() => expect(notices("alert")[0]!.textContent).toContain(failure.message));
    const focus = screen.getByRole("button", { name: "Create" });

    focus.focus();

    key("KeyK", { metaKey: true }, focus);
    expect(document.querySelector(".hint-line.leader")).not.toBeNull();
    expect(document.activeElement).toBe(focus);
    expect(notices("alert")[0]!.textContent).toContain(failure.message);
    key("Escape", {}, focus);
    expect(document.querySelector(".hint-line.leader")).toBeNull();
    expect(document.activeElement).toBe(focus);
    expect(notices("alert")[0]!.textContent).toContain(failure.message);
  });

  it("u2240_the_panel_lists_the_table_and_follows_the_wait", async () => {
    await open();
    expect(document.querySelector(".leader")).toBeNull();
    arm();

    const panel = document.querySelector(".hint-line.leader")!;

    expect(panel.querySelectorAll("button:enabled").length).toBeGreaterThan(0);
    key("Escape");
    expect(document.querySelector(".leader")).toBeNull();
  });
});
