import { cleanup, fireEvent, render, screen, within } from "@solidjs/testing-library";
import { createRoot, flush } from "solid-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { AppSeam } from "../app/seam";
import { createFakeApp } from "../testing/fakeApp";
import { agent, USER } from "../testing/nodes";
import { createTodoUndo } from "../state/undo";
import css from "../ui/Toast.css?raw";
import { createMessageToast, ToastQueueContext } from "../ink/messageToast";
import { requested, takeRequest } from "../feedbackRequest";
import { copy as toastCopy } from "./copy";
import { watchDeletions } from "./deletions";
import { createToastQueue } from "./queue";
import { Toasts } from "./Toasts";
import { by, mountToasts, toastTodo as todo, TOAST_AGENT } from "./toastFixture";

beforeEach(() => vi.useFakeTimers());

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const settle = async () => {
  await vi.advanceTimersByTimeAsync(0);
  flush();
  await vi.advanceTimersToNextFrame();
};

const mountUndo = async (restoreFails = false) => {
  const rpc = async (method: string, params: { operation: string; ids?: number[] }) => {
    switch (method) {
      case "daemon.ping": return { projectKey: "p" };
      case "todo.delete": return { operation: params.operation, deleted: params.ids ?? [], missing: [], state: "deleted" };
      case "todo.restore":
        if (restoreFails) throw new Error("Daemon refused the restore");

        return { operation: params.operation, deleted: [], missing: [], state: "restored", restoration: "r" };
      default: return null;
    }
  };

  // SAFETY: the history under test sends only the methods answered above.
  const app: AppSeam = { ...createFakeApp(), rpc: rpc as never };
  const undo = createRoot(() => createTodoUndo());
  undo.reconnect(app);
  let queue!: ReturnType<typeof createToastQueue>;
  render(() => {
    queue = createToastQueue(() => true, () => {});
    watchDeletions(undo, queue, "/p");

    return <ToastQueueContext value={queue}>
      <Toasts queue={queue} />
    </ToastQueueContext>;
  });

  return { undo, settle, queue: () => queue };
};

const card = (): HTMLElement => {
  const found = document.querySelector<HTMLElement>(".app-toast");

  if (!found) throw new Error("no message on screen");

  return found;
};

const before = (first: Element, second: Element) => Boolean(first.compareDocumentPosition(second) & Node.DOCUMENT_POSITION_FOLLOWING);

const named = (name: string | RegExp) => within(card()).getByRole("button", { name });

it("wb9_a_deleted_message_reads_words_then_undo_then_close", async () => {
  const { undo, settle } = await mountUndo();
  await undo.removeTodos([1], "shelf", { 1: "Launch Notes" });
  await settle();

  expect(card().querySelector(".undo-toast-line")).not.toBeNull();
  expect(before(card().querySelector(".undo-toast-line") ?? card(), named("Undo"))).toBe(true);
  expect(before(named("Undo"), named("Close"))).toBe(true);
  expect(card().querySelector(".undo-toast-undo kbd")).toBeNull();
  expect(card().querySelector(".app-toast-glyph:not(:empty)")).toBeNull();
});

it("wb9_undo_leaves_at_once_and_nothing_replaces_it", async () => {
  const { undo, settle } = await mountUndo();
  await undo.removeTodos([1], "shelf", { 1: "one" });
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await settle();
  await vi.advanceTimersByTimeAsync(500);
  expect(document.querySelector(".app-toast")).toBeNull();
});

it("wb9_a_failed_undo_shows_its_failure_for_ten_seconds", async () => {
  const { undo, settle } = await mountUndo(true);
  await undo.removeTodos([1], "shelf", { 1: "one" });
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await settle();
  await vi.advanceTimersByTimeAsync(300);

  expect(card().querySelector(".undo-toast-undo")).toBeNull();
  expect(card().textContent).toMatch(/restore/i);
  expect(before(card().querySelector(".message-body") ?? card(), named("Dismiss"))).toBe(true);
  await vi.advanceTimersByTimeAsync(9000);
  expect(document.querySelector(".app-toast")).not.toBeNull();
  await vi.advanceTimersByTimeAsync(1500);
  expect(document.querySelector(".app-toast")).toBeNull();
});

const chipped = async (button: HTMLElement) => {
  fireEvent.keyDown(document.body, { key: "Tab" });
  button.focus();
  await vi.advanceTimersByTimeAsync(800);
  flush();

  return screen.getByRole("tooltip").textContent ?? "";
};

it("wb9_undo_tooltip_carries_the_command_z_chip", async () => {
  const { undo, settle } = await mountUndo();
  await undo.removeTodos([1], "shelf", { 1: "Launch Notes" });
  await settle();

  expect(await chipped(named("Undo"))).toMatch(/Undo.*⌘.*Z/s);
});

it("wb9_show_more_tooltip_names_the_count", async () => {
  const { app } = await mountToasts(tree(), { todos: [1, 2, 3].map((id) => todo(id, USER, `task ${id}`)) });

  await raise(app, 3);

  const more = named("Show 2 more");

  expect(await chipped(more)).toContain(more.getAttribute("aria-label"));
});

it("wb9_an_error_orders_retry_report_dismiss_and_each_acts", async () => {
  const queue = createToastQueue(() => true, () => {});
  const run = vi.fn();
  const dismiss = vi.fn();

  takeRequest();
  render(() => {
    createMessageToast({ started: true, message: "Cannot read work.", dismiss, recover: { run } }, queue);

    return <ToastQueueContext value={queue}><Toasts queue={queue} /></ToastQueueContext>;
  });
  await settle();

  const retry = named("Retry");
  const report = card().querySelector("[data-report-failure]");
  const cross = card().querySelector("[data-dismiss-failure]");

  expect(before(retry, report ?? card())).toBe(true);
  expect(before(report ?? card(), cross ?? card())).toBe(true);
  expect(card().querySelector("[aria-label=Close]")).toBeNull();
  fireEvent.click(retry);
  expect(run).toHaveBeenCalledTimes(1);
  fireEvent.click(named("Report…"));
  expect(requested()?.seed).toEqual({ kind: "error", text: "Cannot read work." });
  fireEvent.click(named("Dismiss"));
  expect(dismiss).toHaveBeenCalledTimes(1);
});

it("wb9_update_ready_reads_name_then_is_ready_with_a_mark", async () => {
  const queue = createToastQueue(() => true, () => {});

  render(() => <Toasts queue={queue} />);
  queue.notify({ key: "u", item: "u", kind: "done", name: toastCopy.updateName("roundup", "0.42.0"), line: toastCopy.updateReady, selected: false, open: () => null, project: "/p" });
  await settle();

  expect(named("roundup 0.42.0: is ready")).toBeTruthy();
  expect(card().querySelector(".app-toast-glyph:not(:empty)")).not.toBeNull();
  expect(within(card()).getAllByRole("button")).toHaveLength(2);
});

it.each([
  [["Invoice Export"], "", 'Cleared "Invoice Export"'],
  [["a", "b", "c", "d", "e", "f", "g"], "", "Cleared 7 Agents"],
  [["a", "b"], "1 asking you", "Cleared 2 Agents, kept 1 asking you"],
])("wb9_cleared_words_%#", async (names, kept, words) => {
  const { undo, settle } = await mountUndo();

  // SAFETY: the history only forwards the receipt to a later undo, which this test never presses.
  undo.recordCleared({} as never, names, kept, "rail");
  await settle();

  expect(card().querySelector(".undo-toast-line")?.textContent).toBe(words);
  expect(before(card().querySelector(".undo-toast-line") ?? card(), named("Undo"))).toBe(true);
});

const tree = () => ["a", "b", "c"].map((id) => agent(id, "working", "x", { name: `agent ${id}` }));

const raise = async (app: Awaited<ReturnType<typeof mountToasts>>["app"], count: number) => {
  for (const [index, id] of ["a", "b", "c"].slice(0, count).entries()) app.emit(by({ ...TOAST_AGENT, id }, { name: "todo.updated", data: todo(index + 1, USER, `task ${index + 1}`) }));
  await settle();
};

it("wb9_an_agent_notice_is_one_button_and_the_cross_is_last", async () => {
  const { app } = await mountToasts(tree(), { todos: [todo(1, USER, "task 1")] });

  await raise(app, 1);

  expect(before(named(/agent a.*Changed Todo/), named("Close"))).toBe(true);
  expect(within(card()).getAllByRole("button")).toHaveLength(2);
});

it("wb9_plus_n_sits_before_the_cross_and_names_the_rest", async () => {
  const { app } = await mountToasts(tree(), { todos: [1, 2, 3].map((id) => todo(id, USER, `task ${id}`)) });

  await raise(app, 3);

  expect(before(named(/Changed Todo/), named("Show 2 more"))).toBe(true);
  expect(before(named("Show 2 more"), named("Close"))).toBe(true);
  expect(named("Show 2 more").getAttribute("aria-expanded")).toBe("false");
});

it("wb9_tab_order_runs_words_then_plus_n_then_cross", async () => {
  const { app } = await mountToasts(tree(), { todos: [1, 2].map((id) => todo(id, USER, `task ${id}`)) });

  await raise(app, 2);
  const stops = [...card().querySelectorAll("button")].filter((button) => button.tabIndex >= 0);

  expect(stops).toEqual([named(/Changed Todo/), named("Show 1 more"), named("Close")]);
  expect(document.activeElement).not.toBe(stops[0]);
});

it("wb9_the_pointer_on_the_pill_stops_the_fill", async () => {
  const { app } = await mountToasts(tree(), { todos: [todo(1, USER, "task 1")] });

  await raise(app, 1);
  const bar = card().querySelector<HTMLElement>(".app-toast-bar");

  if (!bar) throw new Error("no fill");


  expect(bar.getAttribute("aria-hidden")).toBe("true");
  fireEvent.pointerEnter(screen.getByRole("region"));
  await settle();
  await vi.advanceTimersByTimeAsync(20_000);
  expect(document.querySelector(".app-toast")).not.toBeNull();
  expect(bar.style.animationPlayState).toBe("paused");
});

it("wb9_reduced_motion_drops_the_fill_in_five_steps", () => {
  const reduced = css.slice(css.indexOf("@media (prefers-reduced-motion: reduce)"));

  expect(reduced).toMatch(/\.app-toast-bar\s*\{[^}]*animation-timing-function:\s*steps\(5\)/);
  expect(reduced).toMatch(/\.app-toast\[data-slot="toast"\]\s*\{[^}]*transition:\s*none/);
});
