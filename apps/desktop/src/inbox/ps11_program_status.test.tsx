import { makeEventListener } from "@solid-primitives/event-listener";
import { cleanup, fireEvent, render, screen } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, expect, it, vi, onTestFinished } from "vitest";
import type { Status } from "@contracts/Status";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { agent, event, info, NOW } from "../testing/nodes";
import { mountTodos } from "../todos/testHarness";
import { AskBar } from "../ask/AskBar";
import { ConnectedProjectContext } from "../state/connectedProject";
import { REVEAL_BUBBLE } from "../bubbles/places";
import { ToastHost } from "../testing/toastHost";

afterEach(cleanup);

beforeEach(() => localStorage.clear());

const status = (kind: Status["kind"], label: string, since = NOW): Status => ({ kind, label, since, finished: "0" });

const mount = async (terminals: TerminalInfo[]) => {
  const m = await mountTodos([], true, [agent("a", "error", "crashed", { name: "alpha", can_resume: true, status: status("error", "crashed", NOW - 5) })]);
  m.app.handlers["terminal.list"] = () => terminals;
  render(() => <ToastHost><ConnectedProjectContext value={m.connected}><AskBar /></ConnectedProjectContext></ToastHost>);
  m.connected.showView(null);
  m.connected.showView("attention");
  await screen.findByRole("region", { name: "Needs you" });
  m.app.emit(event({ name: "terminal.changed" }));
  await m.connected.rail.settled();
  await Promise.resolve();

  return m;
};

const rows = () => [...document.querySelectorAll<HTMLElement>("[data-row]")].map(row => row.getAttribute("data-row")!);

const TERMINALS = [
  info("1", { owner: "/p", title: "cargo build", status: status("needs-you", "Proceed? <b>y</b>", NOW) }),
  info("2", { owner: "/p", title: "cargo test", status: status("error", "2 failed", NOW) }),
  info("3", { owner: "/p", title: "watch", status: status("working", "compiling") }),
  info("4", { owner: "/p", title: "lint", status: status("done", "clean") }),
  info("5", { owner: "/p", title: "shell" }),
];

it("ps11_needs_you_lists_needs_you_and_error_terminals_with_their_names", async () => {
  await mount(TERMINALS);

  expect(rows()).toEqual(["a:a", "a:terminal:2", "a:terminal:1"]);

  const row = document.querySelector<HTMLElement>('[data-row="a:terminal:1"]')!;

  fireEvent.click(row.querySelector(".inbox-row")!);
  await screen.findByText((_, element) => element?.classList.contains("inbox-step") === true && element.textContent === "Proceed? <b>y</b>");
  expect(rows().length).toBe(3);
});

it("ps11_open_focuses_the_reporting_terminal", async () => {
  const m = await mount(TERMINALS);
  const revealed = vi.fn();
  const stopRevealed = makeEventListener(window, REVEAL_BUBBLE, revealed);
  onTestFinished(stopRevealed);

  const row = document.querySelector<HTMLElement>('[data-row="a:terminal:2"]')!;

  fireEvent.click(row.querySelector("button.word")!);

  expect(revealed).toHaveBeenCalledTimes(1);
  expect(revealed).toHaveBeenCalledWith(expect.objectContaining({ detail: "2" }));
  expect(m.connected.rail.selected()).toBeNull();
  stopRevealed();
});

it("ps11_routine_kinds_add_no_entry_and_no_interruption", async () => {
  const m = await mount(TERMINALS);
  const toasts = document.querySelectorAll("[data-toast], [role=alert]").length;

  m.app.emit(event({ name: "terminal.status", data: { id: "1", status: status("working", "building") } }));
  m.app.emit(event({ name: "terminal.status", data: { id: "2", status: null } }));
  await Promise.resolve();
  flush();

  expect(rows()).toEqual(["a:a"]);
  expect(rows().length).toBe(1);
  expect(document.querySelectorAll("[data-toast], [role=alert]").length).toBe(toasts);
});
