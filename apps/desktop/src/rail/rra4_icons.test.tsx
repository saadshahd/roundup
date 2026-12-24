import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { RpcError } from "../app/seam";
import { agent, door, mode, node, workstream } from "../testing/nodes";
import { answerQuestion, questionDialog } from "../shelf/bulkQuestionHarness";
import { copy } from "./copy";
import { exitedTerminal, mountRail, railCallsTo, rowOf } from "./railFixture";

afterEach(cleanup);

const idle = { kind: "idle", label: "", since: 0, finished: "0" } as const;

type Shown = { restart: string | null; run: string | null; more: string | null };

const slotOf = (row: HTMLElement, name: string) => {
  const slot = row.querySelector<HTMLElement>(`.action-slot[data-slot="${name}"]`);

  if (slot === null) throw new Error(`no ${name} slot`);

  return slot;
};

const labelIn = (row: HTMLElement, name: string) => slotOf(row, name).querySelector("button")?.getAttribute("aria-label") ?? null;

const shown = (row: HTMLElement): Shown => ({ restart: labelIn(row, "restart"), run: labelIn(row, "run"), more: labelIn(row, "more") });

const none: Shown = { restart: null, run: null, more: copy.rowActions };

type Setup = { name: string; nodes: Parameters<typeof mountRail>[0]; terminals?: Parameters<typeof mountRail>[1]; failStart?: true; queued?: true; shows: Shown };

const table: Setup[] = [
  { name: "running workstream", nodes: [door("r", "working", "go")], shows: { ...none, run: copy.stop } },
  { name: "stopped workstream with a conversation", nodes: [door("r", "done", "off", { has_conversation: true, can_resume: true })], terminals: [exitedTerminal("r", 0)], shows: { ...none, run: copy.resume } },
  { name: "never started workstream", nodes: [workstream("r")], shows: { ...none, run: copy.startDoor } },
  { name: "queued workstream", nodes: [workstream("r")], queued: true, shows: none },
  { name: "failed start workstream", nodes: [workstream("r")], failStart: true, shows: { ...none, run: copy.retryDoor } },
  { name: "working agent", nodes: [agent("r", "working", "go")], shows: { ...none, run: copy.stop } },
  { name: "idle agent", nodes: [agent("r", "idle", "ok")], shows: { ...none, run: copy.stop } },
  { name: "stopped agent that can resume", nodes: [agent("r", "done", "off", { can_resume: true })], terminals: [exitedTerminal("r", 0)], shows: { ...none, run: copy.resume } },
  { name: "stopped agent that cannot resume", nodes: [agent("r", "done", "off")], terminals: [exitedTerminal("r", 0)], shows: none },
  { name: "running mode", nodes: [mode("r", "saved", { status: idle })], shows: { restart: copy.restart, run: copy.stop, more: copy.rowActions } },
  { name: "stopped mode with a conversation", nodes: [mode("r", "saved", { status: idle, has_conversation: true })], terminals: [exitedTerminal("r", 0)], shows: { restart: copy.restart, run: copy.resume, more: copy.rowActions } },
  { name: "group", nodes: [node("r", { kind: "group" })], shows: none },
];

const mountCase = async (setup: Setup) => {
  const mounted = await mountRail(setup.nodes, setup.terminals ?? [], undefined, undefined, undefined, undefined, undefined, app => {
    if (setup.queued) app.handlers["workstream.queue"] = () => ({ entries: [{ workstream: "r", start: { kind: "afterTodo", todo: 6 } }] });
  });

  if (setup.failStart) {
    mounted.app.handlers["rail.startDoor"] = () => { throw new RpcError(-32001, "no luck"); };
    fireEvent.click(within(rowOf("r")).getByRole("button", { name: copy.startDoor }));
    await waitFor(() => expect(within(rowOf("r")).getByRole("button", { name: copy.retryDoor })).toBeTruthy());
  }

  return mounted;
};

it.each(table)("rra4_each_row_shows_the_table_icons $name", async setup => {
  await mountCase(setup);

  expect(shown(rowOf("r"))).toEqual(setup.shows);
});

it("rra4_icons_sit_in_fixed_slots", async () => {
  await mountRail([
    agent("a", "working", "go", { name: "alpha", order: 0 }),
    agent("b", "done", "off", { name: "beta", order: 1 }),
    mode("m", "saved", { name: "gamma", status: idle, order: 2 }),
    node("g", { kind: "group", name: "delta", order: 3 }),
  ], [exitedTerminal("b", 0)]);

  const rows = ["alpha", "beta", "gamma", "delta"].map(rowOf);

  for (const row of rows) {
    const slots = [...row.querySelectorAll<HTMLElement>(".row-icons > .action-slot")];

    expect(slots.map(slot => slot.dataset.slot)).toEqual(["restart", "run", "more"]);
    for (const button of row.querySelectorAll(".row-icons button")) expect(button.parentElement?.classList.contains("action-slot")).toBe(true);
  }

  expect(labelIn(rows[0]!, "run")).toBe(copy.stop);
  expect(slotOf(rows[1]!, "run").children).toHaveLength(0);
  expect(slotOf(rows[1]!, "restart").children).toHaveLength(0);
  expect(slotOf(rows[0]!, "restart").children).toHaveLength(0);
  expect(labelIn(rows[2]!, "restart")).toBe(copy.restart);
  expect(slotOf(rows[3]!, "run").children).toHaveLength(0);
  for (const row of rows) expect(labelIn(row, "more")).toBe(copy.rowActions);
});

it.each([["working", true], ["idle", false]] as const)("rra4_stop_confirms_as_the_menu_does %s", async (kind, asks) => {
  const { app } = await mountRail([agent("a", kind, "go"), agent("b", kind, "go")]);
  app.handlers["agent.stop"] = () => ({});

  fireEvent.click(within(rowOf("a")).getByRole("button", { name: copy.stop }));

  if (asks) {
    expect((await questionDialog()).title).toBe("Stop a?");
    expect(railCallsTo(app, "agent.stop")).toEqual([]);
    await answerQuestion(true);
  }

  await waitFor(() => expect(railCallsTo(app, "agent.stop")).toEqual([{ id: "a" }]));

  fireEvent.contextMenu(rowOf("b"), { clientX: 1, clientY: 1 });
  await app.pickMenu(copy.stop);

  if (asks) {
    expect((await questionDialog()).title).toBe("Stop b?");
    await answerQuestion(true);
  }

  await waitFor(() => expect(railCallsTo(app, "agent.stop")).toEqual([{ id: "a" }, { id: "b" }]));
});

it.each(table.filter(setup => setup.shows.more !== null))("rra4_the_age_gives_way_on_every_row_with_icons $name", async setup => {
  await mountCase(setup);
  const row = rowOf("r");

  expect(row.querySelector(".row-age")).not.toBeNull();
  expect(row.querySelector(".row-icons")).not.toBeNull();
  expect(row.querySelector(".row-end")?.contains(row.querySelector(".row-age"))).toBe(true);

  fireEvent.pointerEnter(row);
  await waitFor(() => expect(row.dataset.reveal).toBe("shown"));

  expect(getComputedStyle(row.querySelector(".row-age")!).visibility).toBe("hidden");
});
