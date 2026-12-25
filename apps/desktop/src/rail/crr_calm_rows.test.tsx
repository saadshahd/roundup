import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, door, event, workstream } from "../testing/nodes";
import { copy } from "./copy";
import { mountRail, rowOf } from "./railFixture";

afterEach(cleanup);

const stateName = (name: string) => rowOf(name).querySelector(".row-state [role=img]")?.getAttribute("aria-label") ?? "";

it("crr1_a_row_says_no_wait_resume_continue_or_unsent_in_words", async () => {
  await mountRail([
    agent("w", "blocked", "waiting", { name: "waiter", waits: [{ id: "1", kind: "ask", name: "beta", endable: true }] }),
    agent("x", "error", "Claude is overloaded", { name: "spent", resume: { at: null } }),
    agent("c", "working", "busy", { name: "remote", can_continue_here: true }),
    agent("u", "idle", "ready", { name: "stuck", unreachable: "inbox write failed" }),
  ]);

  await waitFor(() => expect(rowOf("stuck").querySelector(".rail-unreachable")).not.toBeNull());

  for (const [name, button] of [["spent", copy.resumeAgent("spent")], ["remote", copy.continueHereAgent("remote")]] as const)
    expect(within(rowOf(name)).getByRole("button", { name: button }).textContent).toBe("");

  expect(rowOf("stuck").querySelector(".rail-unreachable")?.textContent).toBe("");
  expect(within(rowOf("waiter")).queryByRole("button", { name: copy.stopWaiting("beta") })).toBeNull();

  for (const name of ["waiter", "spent", "remote", "stuck"]) expect(rowOf(name).querySelector(".row-age")).not.toBeNull();
});

it("crr2_the_pointer_and_the_keyboard_reveal_a_row_and_selection_does_not", async () => {
  const { rail } = await mountRail([agent("a", "idle", "ready", { name: "alpha" }), agent("b", "idle", "ready", { name: "beta" })]);

  fireEvent.pointerEnter(rowOf("alpha"));
  expect(rowOf("alpha").dataset.reveal).toBe("shown");
  fireEvent.click(rowOf("alpha"));
  fireEvent.pointerLeave(rowOf("alpha"));
  expect(rail.selected()).toBe("a");
  expect(rowOf("alpha").dataset.reveal).toBeUndefined();

  rowOf("beta").focus();
  expect(rowOf("beta").matches(":focus-visible")).toBe(true);
  expect(rowOf("beta").dataset.reveal).toBe("shown");
});

it("crr3_the_state_tooltip_holds_waits_own_work_and_the_queue_place", async () => {
  const { app } = await mountRail([], []);

  app.handlers["rail.tree"] = () => [
    door("w", "working", "busy", { name: "payments", waits: [{ id: "1", kind: "wake", name: "gamma", endable: true }, { id: "2", kind: "shell", name: "build.sh", endable: false }] }),
    workstream("q", { name: "queued" }),
  ];
  app.handlers["workstream.queue"] = () => ({ entries: [{ workstream: "q", start: { kind: "afterTodo", todo: 12 } }] });
  app.emit(event({ name: "rail.changed" }));

  await waitFor(() => expect(stateName("queued")).toContain(copy.afterBadge(12)));
  expect(stateName("payments")).toContain(copy.wakeTip("gamma", 0));
  expect(stateName("payments")).toContain(copy.runs(copy.shells(1)));
});

it("crr8_a_collapsed_workstream_names_its_agents_on_the_chevron_and_shows_no_count", async () => {
  await mountRail([workstream("w", { name: "payments" }), agent("a", "idle", "ready", { parent: "w" }), agent("b", "idle", "ready", { parent: "w" })]);

  fireEvent.click(within(rowOf("payments")).getByRole("button", { name: copy.collapse }));
  await waitFor(() => expect(within(rowOf("payments")).getByRole("button", { name: copy.expandHidden(2) })).toBeTruthy());
  expect(rowOf("payments").querySelector(".hidden-agents")).toBeNull();
});
