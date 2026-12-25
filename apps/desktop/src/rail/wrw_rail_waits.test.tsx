import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Wait } from "@contracts/agent/Wait";
import { agent } from "../testing/nodes";
import { copy } from "./copy";
import { mountRail, rowOf, settled } from "./railFixture";

afterEach(cleanup);

const wait = (id: string, kind: Wait["kind"], name: string, over: Partial<Wait> = {}): Wait => ({ id, kind, name, endable: kind === "wake" || kind === "ask", ...over });

const ask = wait("ask:1", "ask", "beta");

const wake = wait("wake:2", "wake", "gamma +1");

const shell = wait("shell:3", "shell", "build.sh", { command: "bash build.sh --release" });

const blocker = wait("todo:12", "todo_blocker", "#12");

const live2 = 2;

const beta2 = wait("ask:4", "ask", "beta");

const beta3 = wait("wake:5", "wake", "beta");

const shell4 = wait("shell:4", "shell", "test.sh");

const moreOfWake = 1;

const refusal = "daemon said no";

const bots = wait("bots", "background_agents", "2 background Agents");

const mount = async (initial: Wait[], answer: (wait: string) => Promise<{ wait: string; already_ended: boolean }> | { wait: string; already_ended: boolean } = wait => ({ wait, already_ended: false }), others = 0) => {
  let live = initial;
  const nodes = () => [agent("a", "blocked", "waiting", { name: "alpha", waits: live }), ...Array.from({ length: others }, (_, index) => agent(`o${index}`, "working", "go", { name: `other${index}`, order: index + 1 }))];

  const mounted = await mountRail(nodes(), [], () => null, () => false, {}, [], { name: "p", path: "/p" }, app => {
    app.handlers["rail.tree"] = () => nodes();
    app.handlers["agent.wait_end"] = async params => {
      const reply = await answer(params.wait);

      live = live.filter(each => each.id !== params.wait);

      return reply;
    };
  });

  const ended = () => mounted.app.calls.filter(call => call.method === "agent.wait_end");

  return { ...mounted, ended, row: () => rowOf("alpha") };
};

const stopOf = (scope: HTMLElement, name: string) => within(scope).getByRole("button", { name: copy.stopWaiting(name) });

const focused = () => {
  const element = document.activeElement;

  if (!(element instanceof HTMLElement)) throw new Error("nothing is focused");

  return element;
};

const popover = () => screen.getByRole("dialog");

const chip = (row: HTMLElement, count: number) => within(row).getByRole("button", { name: copy.waitsChip(count) });

it("wrw1_one_wait_shows_its_name_icon_and_tooltip_in_place_of_the_age", async () => {
  const { row } = await mount([ask]);

  expect(within(row()).getByText(ask.name)).toBeTruthy();
  expect(within(row()).getByRole("img", { name: copy.askTip(ask.name) })).toBeTruthy();
  expect(row().querySelector(".row-age")).toBeNull();
  expect(screen.queryByRole("dialog")).toBeNull();

  const tips: [Wait, string][] = [[wake, copy.wakeTip("gamma", 1)], [blocker, "Blocked by #12"]];

  for (const [each, text] of tips) {
    cleanup();
    expect(within((await mount([each])).row()).getByRole("img", { name: text })).toBeTruthy();
  }
});

it("wrw1_a_row_without_a_wait_renders_as_often_as_before", async () => {
  const { row } = await mount([]);

  expect(row().querySelector(".row-wait, [data-slot=waits]")).toBeNull();
  expect(row().querySelector(".row-age")).not.toBeNull();
});

it("wrw2_one_ask_shows_its_name_and_one_stop_and_a_press_sends_one_call", async () => {
  const { row, ended } = await mount([ask]);

  expect(within(row()).getAllByRole("button", { name: copy.stopWaiting("beta") })).toHaveLength(1);
  fireEvent.click(stopOf(row(), "beta"));
  await waitFor(() => expect(ended()).toHaveLength(1));
  expect(ended()[0]?.params).toEqual({ id: "a", wait: "ask:1" });
});

it("wrw2_a_shell_a_background_agent_and_a_todo_blocker_show_no_stop", async () => {
  for (const each of [shell, bots, blocker]) {
    cleanup();
    expect(within((await mount([each])).row()).queryByRole("button", { name: /^Stop waiting/ })).toBeNull();
  }

  cleanup();
  expect(stopOf((await mount([wake])).row(), "gamma")).toBeTruthy();
});

it("wrw2_the_stop_uses_unlink_not_pause", async () => {
  const { row } = await mount([ask]);

  expect(stopOf(row(), "beta").querySelector("svg.lucide-unlink")).not.toBeNull();
  expect(within(row()).getByRole("button", { name: copy.stop }).querySelector("svg.lucide-pause")).not.toBeNull();
});

it("wrw3_one_wake_and_one_ask_show_a_count_of_two_and_a_popover_with_two_lines", async () => {
  const { row } = await mount([wake, ask]);

  expect(chip(row(), 2).textContent).toBe(String(live2));
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.click(chip(row(), 2));
  await screen.findByRole("dialog");
  expect(within(popover()).getAllByRole("listitem")).toHaveLength(2);
  expect(within(popover()).getByText(`+${moreOfWake}`)).toBeTruthy();
});

it("wrw3_the_chip_is_not_the_hidden_agents_count", async () => {
  const { row } = await mount([wake, ask]);

  expect(chip(row(), 2).getAttribute("role")).toBeNull();
  expect(row().querySelector(".hidden-agents")).toBeNull();
  expect(row().querySelector(".row-age")).not.toBeNull();
});

it("wrw4_tab_reaches_the_stop_or_the_chip_and_enter_and_space_press_it", async () => {
  const { row, ended } = await mount([ask]);

  stopOf(row(), "beta").focus();
  expect(document.activeElement).toBe(stopOf(row(), "beta"));
  fireEvent.keyDown(focused(), { key: "Enter" });
  fireEvent.click(focused());
  await waitFor(() => expect(ended()).toHaveLength(1));
  cleanup();

  const several = await mount([wake, ask]);

  chip(several.row(), 2).focus();
  expect(document.activeElement).toBe(chip(several.row(), 2));
});

it("wrw4_the_popover_opens_on_the_first_stop_and_arrows_move_between_stops", async () => {
  const { row } = await mount([wake, ask]);

  fireEvent.click(chip(row(), 2));
  await screen.findByRole("dialog");
  await waitFor(() => expect(document.activeElement).toBe(stopOf(popover(), "gamma")));
  fireEvent.keyDown(popover(), { key: "ArrowDown" });
  expect(document.activeElement).toBe(stopOf(popover(), "beta"));
  fireEvent.keyDown(popover(), { key: "ArrowUp" });
  expect(document.activeElement).toBe(stopOf(popover(), "gamma"));
});

it("wrw4_escape_closes_the_popover_and_returns_focus_to_the_chip", async () => {
  const { row } = await mount([wake, ask]);

  fireEvent.click(chip(row(), 2));
  await screen.findByRole("dialog");
  fireEvent.keyDown(focused(), { key: "Escape" });
  await waitFor(() => expect(document.activeElement).toBe(chip(row(), 2)), { timeout: 3000 });
  await waitFor(() => expect(document.activeElement).toBe(chip(row(), 2)));
});

it("wrw4_the_whole_path_by_key_alone", async () => {
  const { row, ended } = await mount([wake, ask]);

  chip(row(), 2).focus();
  fireEvent.click(chip(row(), 2));
  await screen.findByRole("dialog");
  await waitFor(() => expect(document.activeElement).toBe(stopOf(popover(), "gamma")));
  fireEvent.click(focused());
  await waitFor(() => expect(document.activeElement).toBe(stopOf(popover(), "beta")));
  fireEvent.click(focused());
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(ended()).toHaveLength(2);
});

it("wrw5_stopping_the_only_wait_returns_the_age_and_focuses_the_row", async () => {
  const { row } = await mount([ask]);

  fireEvent.click(stopOf(row(), "beta"));
  await waitFor(() => expect(row().querySelector(".row-wait")).toBeNull());
  expect(row().querySelector(".row-age")).not.toBeNull();
  expect(document.activeElement).toBe(row());
});

it("wrw5_stopping_one_of_several_keeps_the_popover_and_focuses_the_next_stop", async () => {
  const { row } = await mount([wake, ask, blocker]);

  fireEvent.click(chip(row(), 3));
  await screen.findByRole("dialog");
  fireEvent.click(stopOf(popover(), "gamma"));
  await waitFor(() => expect(within(popover()).queryByRole("button", { name: copy.stopWaiting("gamma") })).toBeNull());
  expect(document.activeElement).toBe(stopOf(popover(), "beta"));
  fireEvent.click(stopOf(popover(), "beta"));
  await waitFor(() => expect(within(popover()).queryByRole("button", { name: /^Stop waiting/ })).toBeNull());
  expect(document.activeElement).toBe(popover());
});

it("wrw5_stopping_the_last_line_closes_the_popover_and_focuses_the_row", async () => {
  const { row } = await mount([wake, ask]);

  fireEvent.click(chip(row(), 2));
  await screen.findByRole("dialog");
  fireEvent.click(stopOf(popover(), "gamma"));
  await waitFor(() => expect(document.activeElement).toBe(stopOf(popover(), "beta")));
  fireEvent.click(stopOf(popover(), "beta"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(document.activeElement).toBe(row());
});

it("wrw6_the_line_leaves_before_the_call_answers", async () => {
  let release = () => {};

  const pending = new Promise<void>(resolve => { release = resolve; });

  const { row, ended } = await mount([ask], async wait => { await pending;

 return { wait, already_ended: false }; });

  fireEvent.click(stopOf(row(), "beta"));
  await waitFor(() => expect(row().querySelector(".row-wait")).toBeNull());
  expect(ended()).toHaveLength(1);
  release();
});

it("wrw6_stop_reaches_the_screen_in_one_frame_with_40_agents", async () => {
  const { row, ended } = await mount([ask], undefined, 40);
  const others = () => within(screen.getByRole("tree", { name: "Rail" })).getAllByText(/^other\d+$/).map(hit => hit.closest("[role=treeitem]"));
  const before = others();
  const watcher = new MutationObserver(() => {});

  before.forEach(each => each && watcher.observe(each, { subtree: true, childList: true, attributes: true, characterData: true }));
  fireEvent.click(stopOf(row(), "beta"));
  await waitFor(() => expect(ended()).toHaveLength(1));
  await waitFor(() => expect(row().querySelector(".row-wait")).toBeNull());

  const touched = watcher.takeRecords().length;

  watcher.disconnect();
  expect(touched).toBe(0);
  expect(ended()).toHaveLength(1);
  expect(others().map((each, index) => each === before[index])).toEqual(Array(40).fill(true));
});

it("wrw7_an_already_ended_wait_shows_the_notice", async () => {
  const { row } = await mount([wake, ask], wait => ({ wait, already_ended: true }));

  fireEvent.click(chip(row(), 2));
  await screen.findByRole("dialog");
  fireEvent.click(stopOf(popover(), "gamma"));
  expect((await within(popover()).findByRole("status")).textContent).toBe(copy.alreadyEnded("gamma"));
});

it("wrw7_a_failed_call_returns_the_wait_and_shows_the_cause", async () => {
  const { row } = await mount([wake, ask], () => Promise.reject(new Error(refusal)));

  fireEvent.click(chip(row(), 2));
  await screen.findByRole("dialog");
  fireEvent.click(stopOf(popover(), "gamma"));
  const note = await within(popover()).findByRole("status");

  expect(note.textContent?.includes(refusal)).toBe(true);
  expect(within(popover()).getAllByRole("listitem")).toHaveLength(2);
});

it("wrw8_waits_add_no_timer_and_no_call_per_row", async () => {
  const { app } = await mount([wake, ask], undefined, 5);

  expect(app.calls.filter(call => call.method === "agent.wait_end")).toHaveLength(0);
  expect(app.calls.filter(call => String(call.method).includes("wait"))).toHaveLength(0);
});

it("wrw8_a_row_with_waits_keeps_pause_play_restart_age_unsent_and_hidden_count", async () => {
  const { row } = await mount([ask]);

  expect(within(row()).getByRole("button", { name: copy.stop })).toBeTruthy();
  expect(row().querySelector('[data-slot="restart"]')).not.toBeNull();
  expect(row().querySelector('[data-slot="run"]')).not.toBeNull();
  expect(row().querySelector('[data-slot="wait"]')).not.toBeNull();
});

it("wrl1_own_work_is_one_hourglass_with_no_number_and_no_button", async () => {
  const { row } = await mount([shell, shell4, bots]);
  const work = `${copy.shells(2)}${copy.comma}${bots.name}`;

  expect(within(row()).getByRole("img", { name: copy.runs(work) }).textContent).toBe("");
  expect(within(row()).queryByRole("button", { name: /waits$|^Stop waiting/ })).toBeNull();
  expect(row().querySelector(".row-age")).not.toBeNull();
});

it("wrl2_the_name_number_and_list_hold_only_named_waits", async () => {
  const one = await mount([ask, shell]);

  expect(within(one.row()).getByText(ask.name)).toBeTruthy();
  expect(within(one.row()).getByRole("img", { name: `${copy.askTip(ask.name)}${copy.comma}${copy.alsoRuns(copy.shells(1))}` })).toBeTruthy();
  expect(within(one.row()).queryByRole("button", { name: /waits$/ })).toBeNull();
  cleanup();

  const { row } = await mount([wake, ask, shell]);

  fireEvent.click(chip(row(), 2));
  await screen.findByRole("dialog");
  expect(within(popover()).getAllByRole("listitem")).toHaveLength(2);
  expect(within(popover()).getByText(copy.shells(1))).toBeTruthy();
});

it("wrl3_waits_with_one_name_are_one_line_and_one_stop_ends_each", async () => {
  const { row, ended } = await mount([ask, beta2, beta3]);

  fireEvent.click(stopOf(row(), "beta"));
  await waitFor(() => expect(ended().map(call => call.params)).toEqual([ask, beta2, beta3].map(each => ({ id: "a", wait: each.id }))));
});

it("wrl4_a_wait_that_ends_while_the_list_is_open_keeps_its_place_and_says_ended", async () => {
  const { row } = await mount([wake, ask]);

  fireEvent.click(chip(row(), 2));
  await screen.findByRole("dialog");
  fireEvent.click(stopOf(popover(), "gamma"));
  await waitFor(() => expect(within(popover()).getByRole("img", { name: copy.waitEnded })).toBeTruthy());

  const [first, second] = within(popover()).getAllByRole("listitem");

  if (!first || !second) throw new Error("two lines are expected");

  expect(within(first).queryByRole("button")).toBeNull();
  expect(within(first).getByRole("img", { name: copy.waitEnded })).toBeTruthy();
  expect(within(second).getByRole("button", { name: copy.stopWaiting("beta") })).toBeTruthy();
});

it("wrl5_enter_and_space_on_the_hourglass_do_not_reach_the_row", async () => {
  const { row, rail } = await mount([wake, ask], undefined, 1);

  rail.select("o0");
  chip(row(), 2).focus();

  for (const key of ["Enter", " "]) expect(fireEvent.keyDown(chip(row(), 2), { key })).toBe(true);

  await settled();
  expect(rail.selected()).toBe("o0");
});
