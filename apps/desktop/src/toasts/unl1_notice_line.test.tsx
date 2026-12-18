import { cleanup, fireEvent } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { agent, USER } from "../testing/nodes";
import { by, mountToasts, toastTodo as todo } from "./toastFixture";

const AGENTS = ["a", "b", "c"].map((id) => ({
  kind: "agent" as const,
  id,
  parent: null,
}));

const tree = () =>
  AGENTS.map(({ id }) => agent(id, "working", "x", { name: `agent ${id}` }));

const settle = async () => {
  await vi.advanceTimersByTimeAsync(0);
  await vi.advanceTimersToNextFrame();
};

const raise = async (
  app: Awaited<ReturnType<typeof mountToasts>>["app"],
  count: number,
) => {
  for (const [index, actor] of AGENTS.slice(0, count).entries())
    app.emit(
      by(actor, {
        name: "todo.updated",
        data: todo(index + 1, USER, `task ${index + 1}`),
      }),
    );

  await settle();
};

const found = <T,>(element: T | null): T => {
  if (element === null) throw new Error("not on screen");

  return element;
};

const opened = () => found(document.querySelector(".app-toasts")).hasAttribute("data-expanded");

const more = () => document.querySelector<HTMLButtonElement>(".notice-line button[aria-expanded]");

beforeEach(() => vi.useFakeTimers());

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

it("unl1_plus_n_opens_and_folds_the_rest", async () => {
  const { app } = await mountToasts(tree(), {
    todos: [1, 2, 3].map((id) => todo(id, USER, `task ${id}`)),
  });

  await raise(app, 3);

  const button = found(more());

  expect(button.getAttribute("aria-expanded")).toBe("false");
  expect(opened()).toBe(false);

  fireEvent.click(button);
  flush();

  expect(button.getAttribute("aria-expanded")).toBe("true");
  expect(opened()).toBe(true);

  fireEvent.click(button);
  flush();

  expect(button.getAttribute("aria-expanded")).toBe("false");
  expect(opened()).toBe(false);
});

it("unl1_plus_n_leaves_with_the_last_card_and_the_next_toast_starts_folded", async () => {
  const { app, queue } = await mountToasts(tree(), {
    todos: [1, 2, 3].map((id) => todo(id, USER, `task ${id}`)),
  });

  await raise(app, 2);

  fireEvent.click(found(more()));
  flush();
  queue.toast.remove();
  await settle();

  expect(more() === null).toBe(true);

  await raise(app, 2);

  expect(found(more()).getAttribute("aria-expanded")).toBe("false");
  expect(opened()).toBe(false);
});

it("unl1_pointer_or_focus_pauses_the_stack_and_leaves_it_folded", async () => {
  const { app } = await mountToasts(tree(), {
    todos: [1, 2, 3].map((id) => todo(id, USER, `task ${id}`)),
  });

  await raise(app, 3);

  const line = () => found(document.querySelector<HTMLElement>(".notice-line"));
  const region = () => found(document.querySelector<HTMLElement>(".app-toasts"));
  const bar = () => found(document.querySelector<HTMLElement>(".app-toast-bar"));

  expect(bar().style.animationPlayState).not.toBe("paused");

  fireEvent.pointerEnter(region());
  flush();

  expect(bar().style.animationPlayState).toBe("paused");
  expect(line().hasAttribute("data-open")).toBe(false);
  expect(found(more()).getAttribute("aria-expanded")).toBe("false");

  fireEvent.pointerLeave(region());
  flush();

  expect(bar().style.animationPlayState).not.toBe("paused");

  const front = found(document.querySelector<HTMLElement>(".app-toast-action"));

  front.focus();
  flush();
  await settle();

  expect(bar().style.animationPlayState).toBe("paused");
  expect(line().hasAttribute("data-open")).toBe(false);
  expect(found(more()).getAttribute("aria-expanded")).toBe("false");

  front.blur();
  flush();
  await settle();

  expect(bar().style.animationPlayState).not.toBe("paused");
});
