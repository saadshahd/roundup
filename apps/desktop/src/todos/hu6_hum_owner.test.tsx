import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Actor } from "@contracts/Actor";
import type { Comment } from "@contracts/todo/Comment";
import type { RailNode } from "@contracts/agent/RailNode";
import { mountTodos, todo, todoCallsTo } from "./testHarness";

afterEach(cleanup);

const panel = () => screen.getByRole("complementary", { name: "Drawer" });

const HUM: Actor = { kind: "ext", id: "ext:hum", parent: null };

const USER_ACTOR: Actor = { kind: "user", id: "you", parent: null };

const NODE: RailNode = { id: "ext:hum", name: "hum", parent: null, order: 5, kind: "extension", state: "running", health: null, panel: true };

const question = (open: boolean): Comment => ({ id: 1, author: HUM, body: "Merge this change?", created_at: 60_000, read: true, question: { open, choices: ["Approve", "Retry"], facts: [{ icon: "list-checks", label: "Checks", value: "171 tests" }] } });

const mount = async (owner: Actor | null, runsOn: "This Mac" | "GitHub CI", comments: Comment[] = []) => {
  const m = await mountTodos([todo(1, { owner })], true, [NODE]);

  m.app.handlers["extension.capabilities"] = () => [{ dir: "hum", name: "hum", asked: ["todos.own"], granted: ["todos.own"], waiting: [] }];
  m.app.handlers["extension.settings"] = () => ({ dir: "hum", on: true, waiting: [], settings: [{ name: "runsOn", label: "Where it runs", type: "choice", default: "This Mac", choices: ["This Mac", "GitHub CI"], value: runsOn }] });
  m.app.handlers["todo.answer"] = () => ({ ...question(false), id: 2, author: USER_ACTOR, body: "ok", question: null });
  m.store.comments?.set(1, comments);
  const row = await screen.findByRole("button", { name: /^Idle #1 / });
  row.focus();
  fireEvent.keyDown(row, { key: "Enter", code: "Enter" });
  await within(panel()).findByRole("region", { name: "Activity" });

  return m;
};

it("hu6_the_owner_list_offers_an_extension_turned_on", async () => {
  const m = await mount(null, "This Mac");

  fireEvent.click(await within(panel()).findByRole("button", { name: "Unassigned" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "hum" }));

  await waitFor(() => expect(todoCallsTo(m.app, "todo.assign").map(call => call.params)).toEqual([{ id: 1, owner: HUM }]));
});

it("hu6_a_todo_hum_owns_shows_hum_and_where_it_runs", async () => {
  await mount(HUM, "GitHub CI");

  await within(panel()).findByRole("button", { name: "hum" });
  expect(await within(panel()).findByLabelText("Where it runs")).toHaveProperty("textContent", "GitHub CI");
});

it("hu6_a_choice_button_calls_todo_answer", async () => {
  const m = await mount(USER_ACTOR, "This Mac", [question(true)]);

  fireEvent.click(await within(panel()).findByRole("button", { name: "Approve" }));

  await waitFor(() => expect(todoCallsTo(m.app, "todo.answer").map(call => call.params)).toEqual([{ id: 1, choice: "Approve" }]));
});

it("hu6_a_comment_sent_while_asked_calls_todo_answer", async () => {
  const m = await mount(USER_ACTOR, "This Mac", [question(true)]);
  const field = await within(panel()).findByRole<HTMLTextAreaElement>("textbox", { name: "Write a comment" });

  await waitFor(() => expect(field.placeholder).toBe("Answer hum"));
  fireEvent.input(field, { target: { value: "ship it" } });
  fireEvent.click(within(panel()).getByRole("button", { name: "Comment" }));

  await waitFor(() => expect(todoCallsTo(m.app, "todo.answer").map(call => call.params)).toEqual([{ id: 1, text: "ship it" }]));
});
