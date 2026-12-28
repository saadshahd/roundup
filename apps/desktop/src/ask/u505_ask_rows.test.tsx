import { createSignal } from "solid-js";
import { copy } from "./copy";
import { cleanup, screen, waitFor, within } from "@solidjs/testing-library";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { event } from "../testing/nodes";
import { ask, input, mountAskBar as mountQuietAskBar, openAsk, rowTexts } from "./askFixture";

afterEach(cleanup);

const typed = ask("a1", 2, [{ text: "ship it", placement: { kind: "routed", workstream: "ops" }, state: "typed" }]);

describe("u505 an Ask row shows progress from Agent state", () => {
  it("u505_a_row_follows_the_doors_status", async () => {
    const { app } = await mountAskBar([
      ask("a0", 1, [{ text: "later", placement: { kind: "routed", workstream: "lead" }, state: "queued" }]),
      typed,
    ]);

    await waitFor(() => expect(rowTexts()).toEqual([`ship it | ops | ${copy.askSent}`, `later | lead | ${copy.askQueued}${copy.askQueuedCause("lead")}`]));

    app.emit(event({ name: "ask.changed", data: { ask: ask("a0", 1, [{ text: "later", placement: { kind: "routed", workstream: "lead" }, state: "typed" }]) } }));
    await waitFor(() => expect(rowTexts()[1]).toBe(`later | lead | ${copy.askSent}`));
    expect(within(document.querySelectorAll<HTMLElement>(".ask-row")[1]!).getByRole("img", { name: copy.idle })).toBeTruthy();
    app.emit(event({ name: "agent.status", data: { id: "lead", attempt: "1", status_revision: "2", status: { kind: "working", label: "working", since: 2, finished: "0" } } }));
    await waitFor(() => expect(within(document.querySelectorAll<HTMLElement>(".ask-row")[1]!).getByRole("img", { name: copy.working })).toBeTruthy());
  });

  it("u505_selecting_a_row_selects_its_workstream", async () => {
    for (const activation of ["click", "Enter"]) {
      const { app, connected } = await mountAskBar([typed], null, undefined, true);
      const row = await screen.findByRole("button", { name: /ship it/ });
      const before = app.calls.length;

      if (activation === "click") await userEvent.click(row);
      else {
        row.focus();
        await userEvent.keyboard("{Enter}");
      }

      await waitFor(() => expect(connected.rail.selected()).toBe("ops"));
      await waitFor(() => expect(document.querySelector(".pane-screen")?.contains(document.activeElement)).toBe(true));
      expect(input()).toBeNull();
      expect(app.calls.slice(before).filter(call => ["rail.startDoor", "terminal.write"].includes(call.method) || call.method.startsWith("ask."))).toEqual([]);
      cleanup();
    }
  });

  it("u505_arrows_move_between_openable_rows", async () => {
    await mountAskBar([ask("arrows", 1, [
      { text: "first", placement: { kind: "routed", workstream: "lead" }, state: "queued" },
      { text: "plain", placement: { kind: "unclear", question: "Which?", candidates: ["ops"] }, state: "waiting" },
      { text: "last", placement: { kind: "routed", workstream: "ops" }, state: "typed" },
    ])]);
    const first = await screen.findByRole("button", { name: /first/ });
    const last = screen.getByRole("button", { name: /last/ });
    first.focus();

    for (const [key, row] of [["ArrowUp", first], ["ArrowDown", last], ["ArrowDown", last], ["ArrowUp", first]] as const) {
      await userEvent.keyboard(`{${key}}`);
      expect(document.activeElement).toBe(row);
    }
  });

  it("u505_a_row_is_a_button_named_by_its_cells", async () => {
    await mountAskBar([typed, ask("plain", 1, [{ text: "plain", placement: { kind: "new", title: "future" }, state: "placing" }])]);
    expect(await screen.findByRole("button", { name: new RegExp(typed.parts[0]!.text) })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /plain/ })).toBeNull();
  });

  it("u505_a_failed_row_shows_its_reason", async () => {
    await mountAskBar([ask("a1", 1, [{ text: "go", placement: { kind: "routed", workstream: "ops" }, state: "failed", reason: "the Door ended before this reached it" }])]);

    await waitFor(() => expect(document.querySelector(".ask-reason")?.textContent).toBe("the Door ended before this reached it"));
    expect(rowTexts()).toEqual(["go | ops | Failed"]);
  });
});

const mountAskBar = async (...args: Parameters<typeof mountQuietAskBar>) => {
  const mounted = await mountQuietAskBar(...args);

  await openAsk();

  return mounted;
};


it("u2539b_history_shows_each_doors_current_status_once", async () => {
  const { app, connected } = await mountAskBar(Array.from({ length: 12 }, (_, n) => ask(`history-${n}`, n, [
    { text: `Authored request ${n}`, placement: { kind: "routed", workstream: "ops" }, state: "typed" },
  ])));

  await waitFor(() => expect(document.querySelectorAll(".ask-row")).toHaveLength(12));
  expect(document.querySelectorAll(".ask-kind")).toHaveLength(1);
  connected.rail.select("ops");
  await waitFor(() => expect(connected.rail.selected()).toBe("ops"));
  connected.rail.select(null);
  await waitFor(() => expect(document.querySelectorAll(".ask-row")).toHaveLength(0));
  expect(app.calls.filter(call => call.method === "ask.send" || call.method === "terminal.write")).toHaveLength(0);
});

it("u504_empty_overview_mounts_no_attention_or_asks", async () => {
  const { app } = await mountAskBar([], null, []);
  await waitFor(() => expect(app.calls.some(call => call.method === "ask.list")).toBe(true));
  expect(document.querySelector(".ask-parts")).toBeNull();
  expect(document.querySelector(".overview-entry, .inbox-row")).toBeNull();
  expect(document.querySelector(".ask-input")).toBeTruthy();
  expect(app.calls.filter(call => ["ask.send", "agent.spawn", "terminal.write"].includes(call.method))).toHaveLength(0);
});

it("u505_only_sent_parts_viewed_in_their_target_fold", async () => {
  const split = ask("split", 4, [
    { text: "first", placement: { kind: "routed", workstream: "ops" }, state: "typed" },
    { text: "second", placement: { kind: "routed", workstream: "lead" }, state: "queued" },
  ]);

  const [viewing, setViewing] = createSignal(true);
  const { connected, app } = await mountAskBar([split], null, undefined, false, undefined, false, viewing);
  await waitFor(() => expect(document.querySelectorAll(".ask-row")).toHaveLength(2));
  connected.rail.select("lead");
  await waitFor(() => expect(connected.rail.selected()).toBe("lead"));
  connected.rail.select(null);
  connected.rail.select("ops");
  await waitFor(() => expect(connected.rail.selected()).toBe("ops"));
  connected.rail.select(null);
  expect(rowTexts()).toEqual([`second | lead | ${copy.askQueued}${copy.askQueuedCause("lead")}`]);
  setViewing(false);
  connected.rail.select("lead");
  app.emit(event({ name: "ask.changed", data: { ask: { ...split, parts: split.parts.map(part => ({ ...part, state: "typed" })) } } }));
  expect(connected.asks.acknowledged(connected.asks.entries()[0]!, 1)).toBe(false);
  setViewing(true);
  await waitFor(() => expect(connected.rail.selected()).toBe("lead"));
  connected.rail.select(null);
  await waitFor(() => expect(document.querySelectorAll(".ask-row")).toHaveLength(0));
  app.emit(event({ name: "ask.changed", data: { ask: ask("later", 5, [
    { text: "first", placement: { kind: "routed", workstream: "ops" }, state: "typed" },
  ]) } }));
  expect(rowTexts()).toEqual([`first | ops | ${copy.askSent}`]);
  expect(app.calls.filter(call => ["ask.send", "rail.startDoor", "terminal.write"].includes(call.method))).toHaveLength(0);
});


it("u505_acknowledgement_survives_restart_per_project", async () => {
  const path = `/ack-${crypto.randomUUID()}`;
  const first = await mountAskBar([typed], null, undefined, false, path);
  await waitFor(() => expect(document.querySelectorAll(".ask-row")).toHaveLength(1));
  first.connected.rail.select("ops");
  await waitFor(() => expect(first.connected.asks.acknowledged(first.connected.asks.entries()[0]!, 0)).toBe(true));
  first.unmount();
  first.connected.stopTerminalScheme();
  const reopened = await mountAskBar([typed], null, undefined, false, path);
  await waitFor(() => expect(reopened.connected.asks.loadState()).not.toBe("loading"));
  expect(document.querySelectorAll(".ask-row")).toHaveLength(0);
  reopened.unmount();
  reopened.connected.stopTerminalScheme();
  await mountAskBar([typed]);
  await waitFor(() => expect(document.querySelectorAll(".ask-row")).toHaveLength(1));
});

it("u505_waiting_and_failed_parts_keep_recovery_until_resolved", async () => {
  const failed = ask("recover", 1, [
    { text: "waiting", placement: { kind: "unclear", question: "Which?", candidates: ["ops"] }, state: "waiting" },
    { text: "failed", placement: { kind: "routed", workstream: "ops" }, state: "failed", reason: "Door ended. Choose a destination to retry." },
  ]);

  const { connected, app } = await mountAskBar([failed]);
  await waitFor(() => expect(document.querySelectorAll(".ask-back")).toHaveLength(2));
  connected.rail.select("ops");
  await waitFor(() => expect(connected.rail.selected()).toBe("ops"));
  connected.rail.select(null);
  expect(document.querySelectorAll(".ask-back")).toHaveLength(2);
  app.emit(event({ name: "ask.changed", data: { ask: { ...failed, parts: [failed.parts[0]!, { ...failed.parts[1]!, state: "typed" }] } } }));
  expect(document.querySelectorAll(".ask-row")).toHaveLength(2);
  connected.rail.select("ops");
  await waitFor(() => expect(connected.asks.acknowledged(connected.asks.entries()[0]!, 1)).toBe(true));
  connected.rail.select(null);
  expect(document.querySelectorAll(".ask-back")).toHaveLength(1);
  expect(document.querySelectorAll(".ask-row")).toHaveLength(1);
});
