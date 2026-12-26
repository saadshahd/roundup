import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { RpcError } from "../app/seam";
import { notice } from "../testing/notices";
import { HELP_ROWS, hintsFor } from "../keys/chords";
import { agent, event, workstream } from "../testing/nodes";
import { mountTodos, todo, todoEvent, todoCallsTo } from "./testHarness";

afterEach(cleanup);

const owner = { kind: "agent" as const, id: "a", parent: null };

it("u3309_a_digit_assigns_to_that_agent_once_and_focus_returns_to_the_row", async () => {
  const m = await mountTodos([todo(1)], true, [agent("a", "idle", "", { name: "Writer" })]);
  const row = await screen.findByRole("button", { name: "Idle #1 todo 1" });

  row.focus();
  fireEvent.keyDown(row, { key: "1", code: "Digit1" });
  await waitFor(() => expect(todoCallsTo(m.app, "todo.assign").map(call => call.params)).toEqual([{ id: 1, owner }]));
  await waitFor(() => expect(document.activeElement?.closest("[data-todo]")?.getAttribute("data-todo")).toBe("1"));
});

it("u3309_a_digit_without_an_agent_or_for_the_own_owner_calls_nothing", async () => {
  const m = await mountTodos([todo(1, { owner })], true, [agent("a", "idle", "")]);
  const row = await screen.findByRole("button", { name: "Idle #1 todo 1" });

  row.focus();

  for (const key of ["1", "2", "9"]) fireEvent.keyDown(row, { key, code: `Digit${key}` });
  expect(todoCallsTo(m.app, "todo.assign")).toEqual([]);
});



it("u3309_the_keys_are_inert_in_fields_with_modifiers_and_on_done_rows", async () => {
  const m = await mountTodos([todo(1), todo(2, { done: true })], true, [agent("a", "idle", "")]);
  const row = await screen.findByRole("button", { name: "Idle #1 todo 1" });

  row.focus();

  for (const modifier of ["metaKey", "ctrlKey", "altKey", "shiftKey"]) for (const key of ["1", "Enter"]) fireEvent.keyDown(row, { key, code: key === "1" ? "Digit1" : key, [modifier]: true });
  fireEvent.click(screen.getByRole("button", { name: "Add Todo: Overview" }));
  const field = await screen.findByRole("textbox", { name: "New Todo title" });
  fireEvent.keyDown(field, { key: "1", code: "Digit1" });
  fireEvent.keyDown(field, { key: "Escape", code: "Escape" });
  fireEvent.click(screen.getByRole("button", { name: /^1 done/ }));
  const done = await screen.findByRole("button", { name: "Done #2 todo 2" });
  done.focus();
  fireEvent.keyDown(done, { key: "1", code: "Digit1" });
  expect(todoCallsTo(m.app, "todo.assign")).toEqual([]);
});

it("u3310_the_switch_calls_set_auto_once_and_follows_the_event", async () => {
  const m = await mountTodos([todo(1, { home: "w" })], true, [workstream("w", { auto: false })]);
  m.connected.rail.select("w");
  const control = await screen.findByRole("switch", { name: "Auto assign" });
  m.app.handlers["workstream.setAuto"] = () => null;
  fireEvent.click(control);
  await waitFor(() => expect(todoCallsTo(m.app, "workstream.setAuto").map(call => call.params)).toEqual([{ id: "w", auto: true }]));
  expect(control.getAttribute("aria-checked")).toBe("false");
  m.app.handlers["rail.tree"] = () => [workstream("w", { auto: true })];
  m.app.emit(event({ name: "workstream.updated", data: { id: "w", auto: true } }));
  await waitFor(() => expect(control.getAttribute("aria-checked")).toBe("true"));
});

it("u3310_the_switch_is_absent_without_a_workstream", async () => {
  await mountTodos([todo(1)]);
  expect(screen.queryByRole("switch", { name: "Auto assign" })).toBeNull();
});

it("u3310_a_refused_call_keeps_the_state_and_shows_its_cause", async () => {
  const m = await mountTodos([todo(1, { home: "w" })], true, [workstream("w", { auto: false })]);

  m.connected.rail.select("w");
  const refusal = new RpcError(-32003, "Supervisor unavailable; start it and retry");
  m.app.handlers["workstream.setAuto"] = () => { throw refusal; };

  const control = await screen.findByRole("switch", { name: "Auto assign" });

  fireEvent.click(control);
  await waitFor(() => expect(notice("alert").textContent).toContain(refusal.message));
  expect(control.getAttribute("aria-checked")).toBe("false");
});

it("u3309_a_refused_digit_assignment_shows_its_cause_and_keeps_the_owner", async () => {
  const m = await mountTodos([todo(1)], true, [agent("a", "idle", "")]);
  const row = await screen.findByRole("button", { name: "Idle #1 todo 1" });

  const refusal = new RpcError(-32003, "Agent unavailable; choose another owner");
  m.app.handlers["todo.assign"] = () => { throw refusal; };

  row.focus();
  fireEvent.keyDown(row, { key: "1", code: "Digit1" });
  await waitFor(() => expect(notice("alert").textContent).toContain(refusal.message));
  expect(row.closest<HTMLElement>("[data-shelf-group]")?.dataset.shelfGroup).toBe("unassigned");
});

it("u3309_the_digits_are_registered_shelf_bindings_listed_in_help", async () => {
  const agents = Array.from({ length: 9 }, (_, at) => agent(`a${at + 1}`, "idle", "", { name: `Writer ${at + 1}`, order: at }));
  const m = await mountTodos([todo(1)], true, agents);
  const row = await screen.findByRole("button", { name: "Idle #1 todo 1" });

  for (let digit = 1; digit <= 9; digit++) {
    row.focus();
    fireEvent.keyDown(row, { key: String(digit), code: `Digit${digit}` });
    await waitFor(() => expect(todoCallsTo(m.app, "todo.assign")).toHaveLength(digit));
  }

  expect(todoCallsTo(m.app, "todo.assign").map(call => call.params)).toEqual(agents.map(agent => ({ id: 1, owner: { kind: "agent", id: agent.id, parent: null } })));
  expect(HELP_ROWS).toContainEqual(expect.objectContaining({ keys: "1–9" }));
  expect(hintsFor("shelf")).toContainEqual(expect.objectContaining({ keys: "1–9" }));
});
