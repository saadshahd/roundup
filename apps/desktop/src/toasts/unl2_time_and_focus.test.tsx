import { cleanup, createEvent, fireEvent, screen, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { agent, event, USER } from "../testing/nodes";
import { MessageBody } from "../ink/messageToast";
import { UndoBody } from "./UndoBody";
import { TOAST_AGENT as AGENT, alerts, by, mountToasts, status, toastTodo as todo } from "./toastFixture";

type Mounted = Awaited<ReturnType<typeof mountToasts>>;

const NAMES = ["a", "b", "c", "d", "e", "f", "g", "h"];

const tree = () => NAMES.map((id) => agent(id, "working", "x", { name: `agent ${id}` }));

const settle = async () => {
  await vi.advanceTimersByTimeAsync(0);
  await vi.advanceTimersToNextFrame();
};

const found = <T,>(value: T | null | undefined): T => {
  if (value === null || value === undefined) throw new Error("nothing found");

  return value;
};

const cards = () => [...document.querySelectorAll<HTMLElement>(".app-toast")];

/** The user's place: a field outside the notice line, focused before anything happens. */
const typing = () => {
  const field = document.body.appendChild(document.createElement("textarea"));

  field.focus();

  return field;
};

const NOTICE_MS = 5000;

const FAILURE_MS = 10_000;

/** The exit animation's room. */
const EXIT_MS = 400;

type Path = { time: number; raise: (mounted: Mounted) => void | Promise<void> };

const notice = (name: string) => ({ key: name, item: name, kind: "done" as const, name, line: "is ready", selected: false, open: () => null });

const paths = {
  "an Agent that needs the user": { time: NOTICE_MS, raise: ({ app }) => app.emit(status("a", "needs-you")) },
  "an Agent that failed": { time: NOTICE_MS, raise: ({ app }) => app.emit(status("a", "error")) },
  "a changed Todo": { time: NOTICE_MS, raise: ({ app }) => app.emit(by(AGENT, { name: "todo.updated", data: todo(7, USER) })) },
  "a refused Config file": { time: NOTICE_MS, raise: ({ app }) => app.emit(event({ name: "config.problem", data: { file: "modes.toml", cause: "bad key" } })) },
  "an Extension's problem": { time: NOTICE_MS, raise: ({ app }) => app.emit(event({ name: "extension.problem", data: { extension: "hum", cause: "stopped" } })) },
  "a notice for the user's own act": { time: NOTICE_MS, raise: ({ queue }) => queue.notify(notice("roundup 2")) },
  "the summary of many": { time: NOTICE_MS, raise: ({ app }) => NAMES.forEach((id) => app.emit(status(id, "needs-you"))) },
  "a deletion's Undo": { time: NOTICE_MS, raise: ({ queue }) => void queue.message({ id: "undo", body: () => <UndoBody line="Deleted" undo={() => {}} close={() => {}} />, closed: () => {}, started: true, timed: true }) },
  "a view's failure": { time: FAILURE_MS, raise: ({ queue }) => void queue.message({ id: "view", body: () => <MessageBody message="Could not save" dismiss={() => {}} recover={{ run: () => {} }} />, closed: () => {}, started: true }) },
  "a Toast whose target cannot be read": {
    time: FAILURE_MS,
    raise: async ({ app }) => {
      app.emit(by(AGENT, { name: "todo.updated", data: todo(7, USER) }));
      await settle();
      fireEvent.click(screen.getByRole("button", { name: /Changed Todo/ }));
      await vi.advanceTimersByTimeAsync(EXIT_MS);
      expect(alerts()).toHaveLength(1);
    },
  },
} satisfies Record<string, Path>;

beforeEach(() => vi.useFakeTimers());

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
  vi.useRealTimers();
});

it.each(Object.entries<Path>(paths))("unl2a_every_toast_leaves_on_its_time_and_unl2b_focus_stays: %s", async (_name, { time, raise }) => {
  const mounted = await mountToasts(tree(), { unreadable: true });
  const field = typing();

  await raise(mounted);
  await settle();
  expect(cards().length).toBeGreaterThan(0);
  expect(document.activeElement).toBe(field);

  await vi.advanceTimersByTimeAsync(time - EXIT_MS - 100);
  expect(cards().length).toBeGreaterThan(0);
  await vi.advanceTimersByTimeAsync(EXIT_MS * 2 + 100);
  expect(cards()).toHaveLength(0);
  expect(document.activeElement).toBe(field);
});

it("unl2a_steady_events_never_keep_the_summary", async () => {
  const { app } = await mountToasts(tree());

  const summary = () => cards().some((card) => /^And \d+ more$/.test(card.textContent?.trim() ?? ""));

  NAMES.forEach((id) => app.emit(status(id, "needs-you")));
  await settle();
  expect(summary()).toBe(true);

  // One Agent keeps changing, sooner than a notice's time.
  for (let second = 0; second < 10; second += 2) {
    app.emit(status("h", second % 4 === 0 ? "error" : "needs-you"));
    await vi.advanceTimersByTimeAsync(2000);
  }

  expect(summary()).toBe(false);
});

it("unl2a_a_window_that_loses_the_pointer_lets_the_time_run", async () => {
  const { app } = await mountToasts(tree());

  app.emit(status("a", "needs-you"));
  await settle();
  fireEvent.pointerEnter(screen.getByRole("region"));
  await vi.advanceTimersByTimeAsync(NOTICE_MS * 2);
  expect(cards()).toHaveLength(1);

  fireEvent(window, new Event("blur"));
  await vi.advanceTimersByTimeAsync(NOTICE_MS + EXIT_MS);
  expect(cards()).toHaveLength(0);
});

it("unl2b_a_press_on_a_toast_or_plus_n_leaves_focus_where_it_was", async () => {
  const { app, queue } = await mountToasts(tree());

  app.emit(status("a", "needs-you"));
  queue.message({ id: "view", body: () => <MessageBody message="Could not save" dismiss={() => {}} />, closed: () => {}, started: true });
  await settle();

  const front = found(cards()[0]);

  // A browser moves focus on a mousedown unless the page prevents it.
  for (const pressed of [front, within(front).getByRole("alert"), within(front).getByRole("button", { name: "Dismiss" }), screen.getByRole("button", { name: "Show 1 more" })]) {
    const press = createEvent.mouseDown(pressed);

    fireEvent(pressed, press);
    expect(press.defaultPrevented).toBe(true);
  }
});

it("unl2b_a_toast_leaving_with_focus_gives_it_back_not_to_the_next_toast", async () => {
  const { app } = await mountToasts(tree());
  const field = typing();

  app.emit(status("a", "needs-you"));
  app.emit(status("b", "needs-you"));
  await settle();
  screen.getByRole("button", { name: "agent b: Needs you" }).focus();
  fireEvent.keyDown(found(document.activeElement), { key: "Escape" });
  await settle();
  expect(cards().length).toBeGreaterThan(0);
  expect(document.activeElement).toBe(field);
});

it("unl2b_no_key_moves_focus_to_a_toast", async () => {
  const { app } = await mountToasts(tree());
  const field = typing();

  app.emit(status("a", "needs-you"));
  await settle();

  const press = createEvent.keyDown(field, { key: "F6", code: "F6" });

  fireEvent(field, press);
  flush();
  expect(press.defaultPrevented).toBe(false);
  expect(document.activeElement).toBe(field);
});

it("unl2b_a_toast_is_announced_once_and_politely", async () => {
  const { queue } = await mountToasts(tree());

  queue.message({ id: "view", body: () => <MessageBody message="Could not save" dismiss={() => {}} />, closed: () => {}, started: true });
  await settle();
  await vi.advanceTimersByTimeAsync(300);

  const said = [...document.querySelectorAll("[data-ui-sdk-announcer]")].filter((node) => node.textContent?.includes("Could not save"));

  expect(said).toHaveLength(1);
  expect(found(said[0]).getAttribute("aria-live") ?? found(said[0]).getAttribute("role")).toMatch(/polite|status/);
  expect(found(alerts()[0]).getAttribute("aria-live")).toBe("off");
});
