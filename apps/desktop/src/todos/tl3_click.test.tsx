import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent } from "../testing/nodes";
import { mountTodos, todo, todoCallsTo as callsTo, todoRead } from "./testHarness";

afterEach(cleanup);

const by = { kind: "agent" as const, id: "a", parent: null };

const RAIL = [agent("a", "idle", "", { name: "Writer" })];

const row = (name = "Idle #1 todo 1") => screen.findByRole("button", { name });

const drawerOpen = () => document.querySelector(".drawer")?.getAttribute("data-open") === "true";

it("tl3_a_click_opens_once", async () => {
  const { app } = await mountTodos([todo(1)]);
  const button = await row();

  fireEvent.click(button, { detail: 1 });
  await waitFor(() => expect(drawerOpen()).toBe(true));
  await todoRead(app);

  expect(callsTo(app, "todo.get")).toHaveLength(1);

  fireEvent.keyDown(button, { key: "Enter", code: "Enter" });
  await new Promise(resolve => setTimeout(resolve, 0));

  expect(callsTo(app, "todo.get")).toHaveLength(1);
  expect(drawerOpen()).toBe(true);
});

it("tl3_modifier_click_selects_and_takes_focus", async () => {
  const { app } = await mountTodos([todo(1), todo(2)]);
  const first = await row();
  const second = await row("Idle #2 todo 2");

  for (const [target, modifier] of [[first, "shiftKey"], [second, "metaKey"]] as const) {
    (target === first ? second : first).focus();
    fireEvent.click(target, { [modifier]: true, detail: 1 });
    await waitFor(() => expect(document.activeElement).toBe(target));
    expect(target.getAttribute("aria-pressed")).toBe("true");
  }

  expect(drawerOpen()).toBe(false);
  expect(callsTo(app, "todo.get")).toEqual([]);
});

it("tl3_the_icon_completes_and_opens_nothing", async () => {
  const { app } = await mountTodos([todo(1), todo(2, { done: true })]);

  fireEvent.click(await screen.findByRole("checkbox", { name: "Complete todo 1" }));
  await waitFor(() => expect(callsTo(app, "todo.complete").map(call => call.params)).toEqual([{ id: 1 }]));

  fireEvent.click(screen.getByRole("button", { name: /^1 done/ }));
  fireEvent.click(await screen.findByRole("checkbox", { name: "Reopen todo 2" }));
  await waitFor(() => expect(callsTo(app, "todo.reopen").map(call => call.params)).toEqual([{ id: 2 }]));

  expect(callsTo(app, "todo.complete")).toHaveLength(1);
  expect(callsTo(app, "todo.get")).toEqual([]);
  expect(drawerOpen()).toBe(false);
});

it("tl3_keys_act_on_the_focused_row", async () => {
  const { app } = await mountTodos([todo(1), todo(2)], true, RAIL);
  const first = await row();

  first.focus();
  fireEvent.keyDown(first, { key: "1", code: "Digit1" });
  await waitFor(() => expect(callsTo(app, "todo.assign").map(call => call.params)).toEqual([{ id: 1, owner: by }]));

  const second = await row("Idle #2 todo 2");

  second.focus();
  fireEvent.keyDown(second, { key: "o", code: "KeyO" });
  await screen.findByRole("menu");
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape", code: "Escape" });
  await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());

  second.focus();
  fireEvent.keyDown(second, { key: "t", code: "KeyT" });
  await waitFor(() => expect(document.querySelector(".shelf")?.getAttribute("data-triage")).toBe("on"));
});
