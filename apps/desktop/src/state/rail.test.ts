import { createEffect, createRoot, flush } from "solid-js";
import { describe, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { Wait } from "@contracts/agent/Wait";
import type { Status } from "@contracts/Status";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { connectEvents } from "../app/events";
import { RpcError } from "../app/seam";
import { createFakeApp } from "../testing/fakeApp";
import { agent, event, info, node, workstream, door, USER, doorOf } from "../testing/nodes";
import { createRailState, currentOwner, type DismissalStorage } from "./rail";

const workstreamState = (node: RailNode | undefined) => node?.kind === "workstream" ? node.workstream_state : undefined;

const status = (label: string): Status => ({ kind: "working", label, since: 1, finished: "0" });

const open = async (tree: RailNode[], terminals: TerminalInfo[] = []) => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => tree;
  app.handlers["terminal.list"] = () => terminals;
  const events = await connectEvents(app);
  const rail = createRailState(app, events);
  await rail.settled();

  return { app, rail };
};

describe("u3 Rail state", () => {
  it("u3791c_a_refused_resumption_save_adds_no_rail_line", async () => {
    const app = createFakeApp();
    app.handlers["rail.tree"] = () => [door("a", "working", "reading")];
    app.handlers["terminal.list"] = () => [];
    let saves = 0;

    const write = () => {
      saves++;

      return Promise.resolve("resumption refused");
    };

    const rail = createRailState(app, await connectEvents(app), undefined, undefined, { read: () => null, write });
    await rail.settled();
    flush();

    expect(saves).toBe(1);
    expect(rail.storageFailure()).toBeNull();
  });

  it("s3806b_terminal_failure_retains_original_recovery_without_a_rail_row", async () => {
    const target = { id: "7", incarnation: "original" };
    const { app, rail } = await open([workstream("home"), workstream("elsewhere")], [info("7", target)]);
    app.handlers["terminal.close"] = () => null;
    rail.select("home");
    const recovery = () => { void app.rpc("terminal.close", { id: target.id }); };

    rail.commandFailure.showTerminal("Close failed: rejected by Daemon", target, "pane", recovery);
    rail.select("elsewhere");
    await rail.refresh({ terminals: true });

    expect(rail.commandFailure.message()).toBe("Close failed: rejected by Daemon");
    expect(rail.commandFailure.surface()).toBe("pane");
    expect(rail.commandFailure.retry()).toBe(recovery);
    expect(app.calls.filter(call => call.method === "terminal.close")).toEqual([]);
    rail.commandFailure.retry()?.();
    expect(app.calls.filter(call => call.method === "terminal.close")).toEqual([{ method: "terminal.close", params: { id: "7" } }]);
  });

  it.each([
    { acknowledged: { kind: "rail", id: "7" }, retained: true, name: "same-id Rail row" },
    { acknowledged: { kind: "rail", id: null }, retained: true, name: "null-item New Agent" },
    { acknowledged: { kind: "terminal", id: "8", incarnation: "original" }, retained: true, name: "other Terminal" },
    { acknowledged: { kind: "terminal", id: "7", incarnation: "replacement" }, retained: true, name: "other incarnation" },
    { acknowledged: { kind: "terminal", id: "7", incarnation: "original" }, retained: false, name: "original Terminal" },
  ] as const)("s3806b_terminal_failure_acknowledgement_uses_both_namespaces_and_incarnation: $name", async ({ acknowledged, retained }) => {
    const { rail } = await open([workstream("7")], [info("7", { incarnation: "original" })]);
    rail.commandFailure.showTerminal("Close failed", { id: "7", incarnation: "original" });

    if (acknowledged.kind === "rail") rail.commandFailure.acknowledge(acknowledged.id);
    else rail.commandFailure.acknowledgeTerminal(acknowledged);

    flush();
    expect(rail.commandFailure.message()).toBe(retained ? "Close failed" : null);
  });

  it.each(["removed", "replaced", "unrelated"] as const)("s3806b_terminal_failure_tracks_current_incarnation_facts: %s", async (change) => {
    const { app, rail } = await open([workstream("7")], [info("7", { incarnation: "original" }), info("8")]);
    rail.commandFailure.showTerminal("Close failed", { id: "7", incarnation: "original" }, "pane", () => {});
    app.handlers["terminal.list"] = () => change === "removed" ? [info("8")]
      : [info("7", { incarnation: change === "replaced" ? "replacement" : "original" })];
    app.emit(event({ name: "terminal.changed" }));
    await rail.settled();

    expect(rail.commandFailure.message()).toBe(change === "unrelated" ? "Close failed" : null);

    if (change !== "unrelated") {
      expect(rail.commandFailure.retry()).toBeNull();
      app.handlers["terminal.list"] = () => [info("7", { incarnation: "original" })];
      await rail.refresh({ terminals: true });
      expect(rail.commandFailure.message()).toBeNull();
    }
  });

  it("s3806b_terminal_failure_dismissal_releases_recovery", async () => {
    const { rail } = await open([], [info("7")]);
    rail.commandFailure.showTerminal("Close failed", { id: "7", incarnation: "fixture-7" }, "pane", () => {});
    rail.commandFailure.clear();

    flush();
    expect(rail.commandFailure.message()).toBeNull();
    expect(rail.commandFailure.retry()).toBeNull();
  });

  it("s3806b_terminal_acknowledgement_preserves_same_id_rail_failure", async () => {
    const { rail } = await open([workstream("7")], [info("7")]);
    rail.commandFailure.show("Remove failed", "7");
    rail.commandFailure.acknowledgeTerminal({ id: "7", incarnation: "fixture-7" });

    flush();
    expect(rail.commandFailure.message()).toBe("Remove failed");
  });

  it("u3_the_webview_subscribes_before_its_first_rail_tree_and_terminal_list", async () => {
    const order: string[] = [];
    const app = createFakeApp();
    app.handlers["rail.tree"] = () => (order.push("rail.tree"), []);
    app.handlers["terminal.list"] = () => (order.push("terminal.list"), []);
    const subscribe = app.subscribe;
    app.subscribe = async (...args) => {
      order.push("subscribe");

      return subscribe(...args);
    };

    const events = await connectEvents(app);
    await createRailState(app, events).settled();

    expect(order).toEqual(["subscribe", "rail.tree", "terminal.list"]);
  });

  it("u3_rail_changed_refetches_the_tree", async () => {
    const { app, rail } = await open([node("a")]);
    app.handlers["rail.tree"] = () => [node("a"), node("b")];

    app.emit(event({ name: "rail.changed" }));
    await rail.settled();

    expect(rail.nodes.map((each) => each.id)).toEqual(["a", "b"]);
  });

  it("rwe2_a_blocker_added_and_both_todos_deleted_change_the_row_with_no_other_event", async () => {
    let waits: Wait[] = [];
    const { app, rail } = await open([node("a")]);
    app.handlers["rail.tree"] = () => [node("a", { waits })];
    const waitsOfRow = () => doorOf(rail.nodes.find((each) => each.id === "a"))?.waits.map((wait) => wait.name);

    waits = [{ id: "todo:2", kind: "todo_blocker", name: "#2", endable: false }];
    app.emit(event({ name: "rail.changed" }));
    await rail.settled();
    expect(waitsOfRow()).toEqual(["#2"]);

    waits = [];
    app.emit(event({ name: "rail.changed" }));
    await rail.settled();
    expect(waitsOfRow()).toEqual([]);
    expect(app.calls.filter((call) => call.method === "rail.tree")).toHaveLength(3);
  });

  it("rt8881b_nodes_changed_updates_the_rows_it_names_and_reads_no_tree", async () => {
    const { app, rail } = await open([{ ...workstream("ws"), workstream_state: "working" }, node("a")]);
    let reads = 0;
    app.handlers["rail.tree"] = () => {
      reads += 1;

      return [];
    };

    app.emit(event({ name: "rail.nodesChanged", data: [{ ...workstream("ws"), workstream_state: "idle" }] }));
    await rail.settled();

    expect(workstreamState(rail.nodes[0])).toBe("idle");
    expect(rail.nodes.map((each) => each.id)).toEqual(["ws", "a"]);
    expect(reads).toBe(0);
  });

  it("rt8881b_nodes_changed_for_a_row_the_app_lacks_reads_the_tree", async () => {
    const { app, rail } = await open([node("a")]);
    app.handlers["rail.tree"] = () => [node("a"), workstream("ws")];

    app.emit(event({ name: "rail.nodesChanged", data: [workstream("ws")] }));
    await rail.settled();

    expect(rail.nodes.map((each) => each.id)).toEqual(["a", "ws"]);
  });

  it("u6243b_subscription_restart_rereads_the_rail", async () => {
    const stale: RailNode = { ...workstream("ws"), workstream_state: "working" };
    const fresh: RailNode = { ...workstream("ws"), workstream_state: "idle" };
    const { app, rail } = await open([stale]);

    app.handlers["rail.tree"] = () => [fresh];
    const restarted = createRailState(app, await connectEvents(app));
    await restarted.settled();

    expect(workstreamState(rail.nodes[0])).toBe("working");
    expect(workstreamState(restarted.nodes[0])).toBe("idle");

    app.emit(event({ name: "rail.changed" }));
    app.emit(event({ name: "rail.changed" }));
    await restarted.settled();

    expect(restarted.nodes.map((each) => [each.id, workstreamState(each)])).toEqual([["ws", "idle"]]);
  });

  it("u3_agent_status_replaces_one_nodes_status", async () => {
    const { app, rail } = await open([node("a"), node("b")]);

    app.emit(event({ name: "agent.status", data: { status_revision: "2", attempt: "1", id: "b", status: status("editing") } }));

    flush();
    expect(rail.nodes.map((each) => doorOf(each)?.status?.label)).toEqual(["starting", "editing"]);
  });

  it("u3_terminal_exited_marks_the_node_with_that_terminal_id_exited_with_its_code", async () => {
    const { app, rail } = await open([node("a"), node("b")]);

    app.emit(event({ name: "terminal.exited", data: { id: "t-b", code: 3 } }));

    flush();
    expect([rail.exitOf(node("a")), rail.exitOf(node("b"))]).toEqual([null, { kind: "code", code: 3 }]);
  });

  it("u3_terminal_exited_keeps_a_null_code_when_a_signal_ended_the_program", async () => {
    const { app, rail } = await open([node("a")]);

    app.emit(event({ name: "terminal.exited", data: { id: "t-a", code: null } }));

    flush();
    expect(rail.exitOf(node("a"))).toEqual({ kind: "signal" });
  });

  it("u3_a_node_with_no_terminal_id_counts_as_exited", async () => {
    const { rail } = await open([]);

    expect(rail.exitOf(node("a", { terminal_id: null }))).toEqual({ kind: "unknown" });
  });

  it("u3_a_terminal_that_the_first_terminal_list_reports_exited_is_exited", async () => {
    const { rail } = await open([node("a")], [info("t-a", { running: false, exit_code: 1 })]);

    expect(rail.exitOf(node("a"))).toEqual({ kind: "code", code: 1 });
  });

  it("u3_terminal_exited_marks_a_door_whose_terminal_ended", async () => {
    const workstream = node("m", { kind: "workstream", attempt: "1" });
    const { app, rail } = await open([workstream]);

    app.emit(event({ name: "terminal.exited", data: { id: "t-m", code: 2 } }));

    flush();
    expect(rail.exitOf(workstream)).toEqual({ kind: "code", code: 2 });
  });

  it("u3_a_rail_changed_during_an_in_flight_rail_tree_refetches_after_it", async () => {
    const pending = Promise.withResolvers<RailNode[]>();
    let fetches = 0;
    const app = createFakeApp();
    app.handlers["rail.tree"] = () => (++fetches === 1 ? pending.promise : [node("a"), node("b")]);
    const events = await connectEvents(app);
    const rail = createRailState(app, events);

    app.emit(event({ name: "rail.changed" }));
    pending.resolve([node("a")]);
    await rail.settled();

    expect(rail.nodes.map((each) => each.id)).toEqual(["a", "b"]);
  });

  it("rt8881f_a_burst_of_rail_changes_reads_the_tree_twice", async () => {
    const pending = Promise.withResolvers<RailNode[]>();
    let fetches = 0;
    const app = createFakeApp();
    app.handlers["rail.tree"] = () => (++fetches === 1 ? pending.promise : [node("a"), node("b")]);
    app.handlers["terminal.list"] = () => [];
    const rail = createRailState(app, await connectEvents(app));

    for (let burst = 0; burst < 50; burst++) app.emit(event({ name: "rail.changed" }));
    pending.resolve([node("a")]);
    await rail.settled();

    expect(fetches).toBe(2);
    expect(rail.nodes.map((each) => each.id)).toEqual(["a", "b"]);
  });

  it("u3_a_failed_refetch_is_surfaced_as_the_rails_failure", async () => {
    const { app, rail } = await open([node("a")]);
    app.handlers["rail.tree"] = () => Promise.reject(new RpcError(-32603, "daemon is gone"));

    app.emit(event({ name: "rail.changed" }));
    await rail.settled();

    expect(rail.failure()).toBe("daemon is gone");
  });

  it("u3_a_failure_clears_after_a_later_successful_fetch", async () => {
    const { app, rail } = await open([node("a")]);
    app.handlers["rail.tree"] = () => Promise.reject(new RpcError(-32603, "daemon is gone"));
    app.emit(event({ name: "rail.changed" }));
    await rail.settled();
    app.handlers["rail.tree"] = () => [node("a")];

    app.emit(event({ name: "rail.changed" }));
    await rail.settled();

    expect(rail.failure()).toBeNull();
  });

  it("u3_no_node_is_selected_at_start", async () => {
    const { rail } = await open([node("a")]);

    expect(rail.selected()).toBeNull();
  });

  it("u3_selecting_a_node_deselects_the_one_before_it", async () => {
    const { rail } = await open([node("a"), node("b")]);

    rail.select("a");
    rail.select("b");

    flush();
    expect(rail.selected()).toBe("b");
  });

  it("u3_a_node_that_leaves_the_tree_is_no_longer_selected", async () => {
    const { app, rail } = await open([node("a"), node("b")]);
    rail.select("b");
    app.handlers["rail.tree"] = () => [node("a")];

    app.emit(event({ name: "rail.changed" }));
    await rail.settled();

    expect(rail.selected()).toBeNull();
  });

  it("u3_name_of_the_user_is_you", async () => {
    const { rail } = await open([node("a", { name: "auth-refactor" })]);

    expect(rail.nameOf(USER)).toBe("you");
  });

  it("u3_name_of_an_agent_is_its_rail_name", async () => {
    const { rail } = await open([node("a", { name: "auth-refactor" })]);

    expect(rail.nameOf({ kind: "agent", id: "a", parent: null })).toBe("auth-refactor");
  });

  it.each([
    [{ kind: "agent", id: "gone", parent: null }],
    [{ kind: "ext", id: "linter", parent: null }],
  ] as const)("u3_name_of_%j_is_its_id", async (actor) => {
    const { rail } = await open([node("a")]);

    expect(rail.nameOf(actor)).toBe(actor.id);
  });
});


it("u62_old_status_cannot_overwrite_a_restarted_door", async () => {
  const current = node("workstream", { kind: "workstream", attempt: "2", terminal_id: "new" });
  const { app, rail } = await open([current]);
  app.emit(event({ name: "agent.status", data: { status_revision: "2", id: "workstream", attempt: "1", status: { kind: "done", label: "old exit", since: 1, finished: "0" } } }));
  flush();
  expect(rail.nodes[0]).toEqual(current);
  app.emit(event({ name: "agent.status", data: { status_revision: "2", id: "workstream", attempt: "2", status: status("new work") } }));
  flush();
  expect(doorOf(rail.nodes[0])?.status?.label).toBe("new work");
});

it("a7_delayed_same_attempt_status_cannot_replace_a_later_revision", async () => {
  const current = node("door", { kind: "workstream", attempt: "1", status_revision: "3", status: status("recovered") });
  const { app, rail } = await open([current]);
  app.emit(event({ name: "agent.status", data: { id: "door", attempt: "1", status_revision: "2", status: { kind: "error", label: "old failure", since: 0, finished: "0" } } }));
  flush();
  expect(doorOf(rail.nodes[0])?.status?.label).toBe("recovered");
  app.emit(event({ name: "agent.status", data: { id: "door", attempt: "1", status_revision: "4", status: status("new work") } }));
  flush();
  expect(doorOf(rail.nodes[0])?.status?.label).toBe("new work");
});


describe("u62 Door launch failures", () => {
  it("u62_external_start_clears_the_failed_attempt_but_ordinary_refresh_retains_it", async () => {
    const { app, rail } = await open([workstream("r", { attempt: "1", status_revision: "2" })]);
    app.handlers["rail.startDoor"] = () => Promise.reject(new RpcError(-32602, "launch failed"));
    await rail.startDoor("r");
    await rail.refresh();
    expect(rail.doorFailure("r")).toBe("launch failed");
    app.handlers["rail.tree"] = () => [door("r", "working", "ready", { attempt: "2" })];
    app.emit(event({ name: "rail.changed" }));
    await rail.settled();
    expect(rail.doorFailure("r")).toBeNull();
  });

  it("u7498c_an_unknown_start_outcome_keeps_its_line_and_offers_no_retry", async () => {
    const { app, rail } = await open([workstream("r")]);
    app.handlers["rail.startDoor"] = () => Promise.reject(new Error("the Daemon is gone"));
    await rail.startDoor("r");
    expect(rail.doorFailure("r")).not.toBeNull();
    expect(rail.doorRetryable("r")).toBe(false);
    app.handlers["rail.startDoor"] = () => Promise.reject(new RpcError(-32602, "launch failed"));
    await rail.startDoor("r");
    expect(rail.doorRetryable("r")).toBe(true);
  });

  it("u62_a_newer_ended_attempt_clears_the_obsolete_start_failure", async () => {
    const { app, rail } = await open([workstream("r", { attempt: "1" })]);
    app.handlers["rail.startDoor"] = () => Promise.reject(new RpcError(-32602, "launch failed"));
    await rail.startDoor("r");
    app.handlers["rail.tree"] = () => [workstream("r", { attempt: "2" })];
    await rail.refresh();
    expect(rail.doorFailure("r")).toBeNull();
  });

  it("u62_a_late_start_rejection_does_not_cover_an_external_run_that_already_ended", async () => {
    const { app, rail } = await open([workstream("r")]);
    let reject!: (error: Error) => void;
    app.handlers["rail.startDoor"] = () => new Promise((_, fail) => { reject = fail; });
    const starting = rail.startDoor("r");
    app.handlers["rail.tree"] = () => [door("r", "working", "ready", { attempt: "2" })];
    await rail.refresh();
    app.handlers["rail.tree"] = () => [workstream("r", { attempt: "2" })];
    await rail.refresh();
    reject(new Error("old launch failed"));
    await starting;
    expect(rail.doorFailure("r")).toBeNull();
  });

  it("u62_a_late_start_rejection_does_not_cover_an_external_success", async () => {
    const { app, rail } = await open([workstream("r")]);
    let reject!: (error: Error) => void;
    app.handlers["rail.startDoor"] = () => new Promise((_, fail) => { reject = fail; });
    const starting = rail.startDoor("r");
    app.handlers["rail.tree"] = () => [door("r", "working", "ready", { attempt: "2" })];
    await rail.refresh();
    reject(new Error("old launch failed"));
    await starting;
    expect(rail.doorFailure("r")).toBeNull();
  });
});


it("u4523_current_owner_uses_rail_identity_and_liveness", async () => {
  const actor = { kind: "agent", id: "a", parent: null } as const;
  const { app, rail } = await open([node("a", { name: "Renamed" }), node("other", { name: "Renamed" })]);

  const cases = [
    { tree: [node("a", { name: "Original" })], owner: actor, exited: false, expected: { id: "a", name: "Original", live: true } },
    { tree: [node("a", { name: "Renamed", status: { kind: "done", label: "done", since: 0, finished: "0" } })], owner: actor, exited: false, expected: { id: "a", name: "Renamed", live: true } },
    { tree: [node("a", { name: "Renamed" })], owner: actor, exited: true, expected: { id: "a", name: "Renamed", live: false } },
    { tree: [node("a", { name: "Renamed", terminal_id: null })], owner: actor, exited: false, expected: { id: "a", name: "Renamed", live: false } },
    { tree: [], owner: actor, exited: false, expected: undefined },
    { tree: [], owner: { ...actor, id: "missing" }, exited: false, expected: undefined },
    { tree: [], owner: USER, exited: false, expected: undefined },
    { tree: [], owner: null, exited: false, expected: undefined },
  ];

  for (const row of cases) {
    app.handlers["rail.tree"] = () => [...row.tree, node("other", { name: "Renamed" })];
    app.handlers["terminal.list"] = () => row.exited ? [info("t-a", { running: false })] : [];
    await rail.refresh({ terminals: true });
    expect(currentOwner(rail, row.owner)).toEqual(row.expected);
  }
});

describe("U5151c", () => {
  const failed = (revision: string, attempt = "1") => agent("a", "error", "Claude's servers failed", { attempt, status_revision: revision });

  const storageDouble = (saved: string[] | null = null): DismissalStorage & { saved: () => string[] | null } => {
    let kept = saved;

    const write = async (keys: string[]) => {
      kept = keys;

      return null;
    };

    return { read: () => kept, write, saved: () => kept };
  };

  const mount = async (tree: RailNode[], dismissals: DismissalStorage) => {
    const app = createFakeApp();
    app.handlers["rail.tree"] = () => tree;
    app.handlers["terminal.list"] = () => [];
    const rail = createRailState(app, await connectEvents(app), undefined, dismissals);
    await rail.settled();

    return { app, rail };
  };

  it("u5151c_dismissal_is_scoped_to_one_failure", async () => {
    const store = storageDouble();
    const first = await mount([failed("1")], store);

    first.rail.dismiss(first.rail.nodes[0]!);
    const reloaded = await mount([failed("1")], storageDouble(store.saved()));
    const otherProject = await mount([failed("1")], storageDouble());
    const laterRevision = await mount([failed("2")], storageDouble(store.saved()));
    const laterAttempt = await mount([failed("1", "2")], storageDouble(store.saved()));

    expect(reloaded.rail.dismissed(reloaded.rail.nodes[0]!)).toBe(true);
    expect(otherProject.rail.dismissed(otherProject.rail.nodes[0]!)).toBe(false);
    expect(laterRevision.rail.dismissed(laterRevision.rail.nodes[0]!)).toBe(false);
    expect(laterAttempt.rail.dismissed(laterAttempt.rail.nodes[0]!)).toBe(false);
    expect(first.app.calls.map(call => call.method)).not.toContain("agent.send");
  });

  it("u5151c_next_status_replaces_the_failure", async () => {
    const { app, rail } = await mount([failed("1")], storageDouble());

    app.emit(event({ name: "agent.status", data: { status_revision: "2", attempt: "1", id: "a", status: status("working again") } }));

    flush();
    expect(doorOf(rail.nodes[0])?.status?.kind).toBe("working");
    expect(rail.dismissed(rail.nodes[0]!)).toBe(false);
    expect(app.calls.filter(call => !call.method.startsWith("rail.") && !call.method.startsWith("terminal.list"))).toEqual([]);
  });
});

describe("U5991 pending changes", () => {
  const framesOf = (rail: { readonly nodes: readonly RailNode[] }): string[][] => {
    const frames: string[][] = [];

    createRoot(() => createEffect(() => rail.nodes.map(each => each.id), ids => { frames.push(ids); }));
    flush();

    return frames;
  };

  it("u5991f_no_frame_shows_both_a_pending_change_and_the_daemons_row", async () => {
    const { app, rail } = await open([node("kept"), node("leaving")]);
    const frames = framesOf(rail);

    const shown = rail.hide(["leaving"]);
    const drawn = rail.drawNew("agent", "New", null);
    app.handlers["rail.tree"] = () => [node("kept"), node("leaving"), node("made")];
    app.emit(event({ name: "rail.changed" }));
    await rail.refresh();
    drawn();
    shown();
    flush();

    const added = (ids: string[]) => ids.filter(id => id !== "kept" && id !== "leaving");

    expect(frames.slice(2).every(ids => added(ids).length === 1), JSON.stringify(frames)).toBe(true);
    expect(frames.slice(1, -1).some(ids => ids.includes("leaving")), JSON.stringify(frames)).toBe(false);
    expect(frames.at(-1)).toEqual(["kept", "leaving", "made"]);
  });

  it("u7736_a_new_workstream_row_reads_auto_on_before_the_daemon_row", async () => {
    const { rail } = await open([node("kept")]);

    const lift = rail.drawNew("workstream", "New", null);
    flush();
    const drawn = rail.nodes.find(each => each.id !== "kept");
    lift();

    expect(drawn?.kind === "workstream" && drawn.auto).toBe(true);
  });

  it("u7736_the_shared_workstream_fixture_makes_auto_on", () => {
    expect(workstream("w").auto).toBe(true);
    expect(workstream("w", { auto: false }).auto).toBe(false);
  });

  it("u5991a_events_wait_while_a_fetch_runs", async () => {
    const { app, rail } = await open([node("a", { name: "Old" })]);
    const answer = Promise.withResolvers<RailNode[]>();
    app.handlers["rail.tree"] = () => answer.promise;

    const refreshed = rail.refresh();
    app.emit(event({ name: "rail.renamed", data: { id: "a", name: "New" } }));
    flush();
    expect(rail.nodes[0]?.name).toBe("Old");
    answer.resolve([node("a", { name: "Old" })]);
    await refreshed;
    await rail.settled();

    expect(rail.nodes[0]?.name).toBe("New");
  });

  it("u6000a_a_launch_shows_until_the_daemon_row_arrives", async () => {
    const ended = agent("a", "done", "finished");
    const { app, rail } = await open([ended]);

    const first = rail.launch("a");
    const second = rail.launch("a");
    app.handlers["rail.tree"] = () => [ended];
    await rail.refresh();
    expect([rail.launching("a"), doorOf(rail.nodes[0])?.status?.label]).toEqual([true, "starting"]);

    first();
    first();
    flush();
    expect([rail.launching("a"), doorOf(rail.nodes[0])?.status?.label]).toEqual([true, "starting"]);

    app.handlers["rail.tree"] = () => [agent("a", "working", "editing")];
    await rail.refresh();
    second();

    flush();
    expect([rail.launching("a"), doorOf(rail.nodes[0])?.status?.label]).toEqual([false, "editing"]);
  });

  it.each([
    ["hide", (rail: Awaited<ReturnType<typeof open>>["rail"]) => rail.hide(["a"])],
    ["draw", (rail: Awaited<ReturnType<typeof open>>["rail"]) => rail.draw(tree => tree.map(each => ({ ...each, name: "Asked" })))],
    ["launch", (rail: Awaited<ReturnType<typeof open>>["rail"]) => rail.launch("a")],
  ] as const)("u5172a_a_refused_change_stands_down_%s", async (_name, show) => {
    const kept = agent("a", "done", "finished", { name: "Kept" });
    const { rail } = await open([kept]);
    const lift = show(rail);
    flush();
    expect(rail.nodes).not.toEqual([kept]);
    lift();

    flush();
    expect(rail.nodes).toEqual([kept]);
    expect(rail.launching("a")).toBe(false);
  });
});
