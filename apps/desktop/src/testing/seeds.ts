import { descendantsOf } from "../state/railTopology";
import { padReadStorage } from "../pads/padRead";
import type { Actor } from "@contracts/Actor";
import type { Event as DaemonEvent } from "@contracts/Event";
import type { EventData } from "@contracts/EventData";
import type { Kind } from "@contracts/Kind";
import type { Message } from "@contracts/message/Message";
import type { ContextPart } from "@contracts/agent/ContextPart";
import type { ContextPartKind } from "@contracts/agent/ContextPartKind";
import type { ConversationOverview } from "@contracts/agent/ConversationOverview";
import type { RailNode } from "@contracts/agent/RailNode";
import { isDoor } from "../state/doorNode";
import type { DoorNode } from "../state/doorNode";
import type { KeptReason } from "@contracts/agent/KeptReason";
import type { ImportCandidate } from "@contracts/project/ImportCandidate";
import type { ImportOutcome } from "@contracts/project/ImportOutcome";
import type { Removal } from "@contracts/agent/Removal";
import type { Pad } from "@contracts/pad/Pad";
import type { Todo } from "@contracts/todo/Todo";
import type { RpcMethodName } from "@contracts/methods";
import { CONTRACT } from "@contracts/contract";
import { RpcError } from "../app/seam";
import type { Project } from "../app/seam";
import { createFakeApp } from "./fakeApp";
import { fromBase64, toBase64 } from "../terminal/base64";
import type { FakeApp } from "./fakeApp";
import { agent, mode, workstream, MINUTE, door, USER } from "./nodes";
import { padHandlers, todoHandlers } from "./stores";

const CONFLICT = -32003;

const NOT_FOUND = -32001;

const KINDS: Kind[] = ["error", "needs-you", "blocked", "working", "idle", "done"];

export const SEEDS = ["first-run", "first-run-five", "first-run-missing-binary", "agents-10", "menu-bar-10", "tree-40", "selection", "daemon-exits", "conflict", "empty-project", "door-stopped", "door-report", "earlier-run", "context-bar", "tabs-8", "bubbles", "resources", "import-candidates", "note-queue"] as const;

export type SeedName = (typeof SEEDS)[number];

export const isSeedName = (name: string): name is SeedName => SEEDS.some((seed) => seed === name);

type Split = ContextPart[] | undefined;

const contextBarAgents = (now: number): RailNode[] => {
  const split = (...pairs: [ContextPartKind, number][]): ContextPart[] => pairs.map(([kind, tokens]) => ({ kind, tokens }));

  const rows: [string, string, number, number, Split][] = [
    ["split-agent", "full split", 84000, 200000, split(["system", 6000], ["tools", 18000], ["files", 12000], ["conversation", 40000], ["other", 8000])],
    ["bare-agent", "no split", 84000, 200000, undefined],
    ["dense-agent", "densest split", 500000, 1000000, split(["system", 3], ["tools", 120000], ["files", 90000], ["conversation", 250000], ["other", 39997])],
    ["full-agent", "96 percent", 192000, 200000, split(["system", 6000], ["tools", 18000], ["conversation", 168000])],
  ];

  return rows.map(([id, name, used, limit, context_parts], order) => {
    const overview: ConversationOverview = { program: "Claude Code", id: `${id}-session`, used, limit };

    if (context_parts) overview.context_parts = context_parts;

    return agent(id, "done", "finished", { name, order, terminal_id: null, status: statusAt(now, "done", "finished", 0), overview });
  });
};

const PROJECT: Project = { name: "harness", path: "/Users/you/harness" };

/** What the page can do to the Daemon the App is talking to. */
export type Controls = {
  app: FakeApp;
  emit(event: DaemonEvent): void;
  /** Replaces one node's Status and sends `agent.status`, as the Daemon does when an Adapter decides a new Kind. */
  setStatus(id: string, kind: Kind, label: string): void;
  /** The Terminal prints `text`: its bytes reach that Terminal's output subscription only, if it has one. */
  writeOutput(terminalId: string, text: string): void;
  /** Makes the Todos and Pads created from now on belong to `actor`, as when that Agent made them; the user until called. */
  actAs(actor: Actor): void;
  /** Makes the next `rpc` call of `method` reject with `code` and `message`; the App's own polls, such as `machine.list` on its tick, never take it. Throws at once when `method` is no Daemon method, as a typo in a page-evaluated call would otherwise never fire. */
  failNext(code: number, message: string, method: RpcMethodName): void;
  /** The error a Daemon refusal throws, for a handler that must refuse one method. */
  refusal(code: number, message: string): Error;
};

const statusAt = (now: number, kind: Kind, label: string, minutesAgo: number) => ({
  kind,
  label,
  since: now - minutesAgo * MINUTE,
  finished: "0",
});

const cyclingAgents = (now: number, count: number, parentOf: (index: number) => string | null): RailNode[] =>
  Array.from({ length: count }, (_, index) => {
    const kind = KINDS[index % KINDS.length] ?? "idle";
    const name = `agent-${index + 1}`;

    return agent(name, kind, `${kind} label ${index + 1}`, {
      parent: parentOf(index),
      order: index,
      status: statusAt(now, kind, `${kind} label ${index + 1}`, index * 3 + 1),
      can_resume: kind === "error",
    });
  });

/** Workstreams nested two deep, a Door with children and long names; 38 nodes in all. */
const nestedTree = (now: number): RailNode[] => [
  workstream("backend", { name: "backend" }),
  workstream("auth", { name: "auth-refactor", parent: "backend" }),
  door("payments", "working", "coordinating 3 children", {
    name: "payments workstream with a very long name that overflows the rail",
    order: 1,
    status: statusAt(now, "working", "coordinating 3 children", 42),
  }),
  agent("migrate", "needs-you", "asks: keep v1 routes? and a long label that should truncate in the live line", {
    name: "migrate-db",
    parent: "backend",
    order: 1,
    status: statusAt(now, "needs-you", "asks: keep v1 routes? and a long label that should truncate in the live line", 4),
    worktree: { path: "/p/.roundup/migrate", branch: "roundup/migrate", adopted: false, base: "main" },
  }),
  agent("tokens", "working", "editing src/auth/token.rs", {
    name: "token-rotation",
    parent: "auth",
    status: statusAt(now, "working", "editing src/auth/token.rs", 12),
  }),
  agent("logins", "error", "tests failed: 3", {
    name: "login-store",
    parent: "auth",
    order: 1,
    can_resume: true, has_conversation: true, feedback_drafts: 0,
    status: statusAt(now, "error", "tests failed: 3", 1),
  }),
  agent("docs", "done", "finished", { parent: "auth", order: 2, status: statusAt(now, "done", "finished", 30), final_text: { attempt: "1", turn: "1", finished: "0", kind: "empty" } }),
  ...cyclingAgents(now, 31, (index) => (index % 3 === 0 ? "payments" : null)),
];

/** U347: the Shelf shows what a running Agent owns, so every other seeded Todo belongs to `tokens`, and the user's Pads to the running Door `payments`. */
const RUNNING: Actor = { kind: "agent", id: "tokens", parent: null };

const todosAt = (now: number): Todo[] =>
  Array.from({ length: 8 }, (_, index) => ({
    id: index + 1,
    title: index === 2 ? "a very long todo title that goes on and on past the width of the shelf column" : `todo ${index + 1}`,
    body: "body text",
    done: index === 6,
    revision: 1,
    blockers: index === 3 ? [3, 5] : [],
    blocked: index === 3,
    created_at: now,
    updated_at: now,
    creator: index % 2 === 0 ? RUNNING : USER,
    home: null,
    owner: null,
    refs: [],
    priority: null,
    pr: null,
  }));

const padsAt = (now: number): Pad[] =>
  Array.from({ length: 4 }, (_, index) => ({
    incarnation: `fixture-${index}`,
    name: index === 1 ? "a-pad-with-a-very-long-name-here" : `pad-${index}`,

    text: "# hello\nsome text\n".repeat(30),
    updated_at: now,
    revision: 1,
    creator: { kind: "user" as const, id: "you", parent: null },
    home: index % 2 === 1 ? "payments" : null,
    visibility: "shown" as const,
  }));

const exitCodeOf = (target: RailNode): number | null => {
  if (!isDoor(target)) return null;

  if (target.status?.kind === "error") return 1;

  return target.status?.kind === "done" ? 0 : null;
};

/** Installs a Daemon that keeps the Rail, Todos and Pads in memory and sends the Events a real one sends after the same write. */
const installDaemon = (app: FakeApp, tree: RailNode[], now: number, withShelf: boolean, withBubbles = false, withImports = false): Controls => {
  const nodes = structuredClone(tree).map((other) =>
    other.kind === "agent" ? { ...other, can_save_as_mode: true, can_make_workstream: other.parent === null && other.can_resume } : other,
  );

  const exits = new Map<string, number | null>();
  const outputOffsets = new Map<string, number>();
  const outputBytes = new Map<string, Uint8Array[]>();

  for (const other of nodes) {
    if (isDoor(other) && other.terminal_id && exitCodeOf(other) !== null) exits.set(other.terminal_id, exitCodeOf(other));
  }

  const send = (data: EventData) => app.emit({ actor: USER, ...data });

  // A real Daemon sends its Event in a task of its own, so the App's redraw for it never shares the write's task.
  const changed = <T,>(value: T): T => {
    setTimeout(() => send({ name: "rail.changed" }), 0);

    return value;
  };

  const find = (id: string): RailNode => {
    const found = nodes.find((other) => other.id === id);

    if (!found) throw new RpcError(NOT_FOUND, `not found: node ${id}`);

    return found;
  };

  const findDoor = (id: string): DoorNode => {
    const found = find(id);

    if (!isDoor(found)) throw new RpcError(CONFLICT, `${id} is a Group: it has no Door`);

    return found;
  };

  const append = (parent: string | null, made: (id: string, order: number) => RailNode): RailNode => {
    const added = made(`n${nodes.length + 1}`, nodes.filter((other) => other.parent === parent).length);
    nodes.push(added);

    return changed(added);
  };

  const exit = (terminalId: string) => {
    exits.set(terminalId, null);
    send({ name: "terminal.exited", data: { id: terminalId, code: null } });
  };

  let maker: Actor = USER;

  Object.assign(
    app.handlers,
    todoHandlers({ todos: withShelf ? todosAt(now) : [] }, send, () => maker),
    padHandlers({ pads: withShelf ? padsAt(now) : [], history: [{ actor: USER, verb: "wrote", item: "todo:1", at: now - 5 * MINUTE }] }, send, () => maker),
  );
  app.handlers["rail.tree"] = () => structuredClone(nodes);

  const candidates: ImportCandidate[] = withImports ? Array.from({ length: 10 }, (_, index) => ({
    source: `s${index}`,
    title: `調査と実装 — résumé — ${"Long conversation title ".repeat(8)}${index}`,
    cwd: `packages/deep/${"folder/".repeat(10)}destination-${index}`,
    last_activity_ms: BigInt(now - index * MINUTE),
    revision: `r${index}`,
  })) : [];

  const imported = new Map<string, ImportOutcome>();
  let refuseFirst = withImports;

  app.handlers["project.importDiscover"] = () => ({
    candidates: structuredClone(candidates.filter((candidate) => !imported.has(candidate.source))),
    excluded: withImports ? [{ source: "missing", cause: "missingDirectory", reason: "Source unavailable: recorded folder no longer exists.", title: null, last_activity_ms: 1700000000000n }] : [],
  });
  app.handlers["project.importCommit"] = ({ selections }) => ({ outcomes: selections.map((selection): ImportOutcome => {
    const previous = imported.get(selection.source);

    if (previous) return previous;

    const candidate = candidates.find((each) => each.source === selection.source && each.revision === selection.revision);
    const error = !candidate ? { code: -32003, message: "Source changed: refresh and choose again.", outcome: "failed" as const } : selection.source === "s0" && refuseFirst ? { code: -32003, message: "Copy refused: source unreadable. Retry.", outcome: "failed" as const } : null;

    if (error || !candidate) {
      refuseFirst = false;

      return { source: selection.source, workstream: null, agent: null, error };
    }

    const parent = append(null, (id, order) => workstream(id, { name: candidate.title, order, status: null }));
    const child = append(parent.id, (id, order) => agent(id, "done", "", { name: candidate.title, parent: parent.id, order, status: null, terminal_id: null, attempt: null, status_revision: null, can_resume: true }));
    const outcome = { source: candidate.source, workstream: parent.id, agent: child.id, error: null };
    imported.set(candidate.source, outcome);

    return outcome;
  }) });

  const owned = new Map<string, { owner: string; title: string | null }>();
  let ownedCount = 0;

  const start = (owner: string, title: string | null) => {
    ownedCount += 1;

    const id = `${100 + ownedCount}`;

    owned.set(id, { owner, title });
    queueMicrotask(() => send({ name: "terminal.changed" }));

    return { terminal_id: id };
  };

  app.handlers["terminal.list"] = () =>
    [...new Set([...nodes.flatMap((node) => isDoor(node) && node.terminal_id ? [node.terminal_id] : []), ...owned.keys(), ...exits.keys()])].map((id) =>
      ({ id, incarnation: `seed-${PROJECT.path}-${id}`, cwd: PROJECT.path, title: owned.get(id)?.title ?? null, program: "zsh", running: !exits.has(id), exit_code: exits.get(id) ?? null, owner: owned.get(id)?.owner ?? null }));
  app.handlers["terminal.open"] = ({ workstream }) => start(workstream ?? PROJECT.path, null);
  app.handlers["agent.run"] = ({ id, command }) => start(id, command[0]?.split("/").pop() ?? null);
  app.handlers["terminal.close"] = ({ id }) => {
    if (!owned.delete(id)) throw new RpcError(NOT_FOUND, `not found: terminal ${id}`);

    exits.delete(id);
    queueMicrotask(() => send({ name: "terminal.changed" }));

    return null;
  };

  app.handlers["agent.spawn"] = ({ parent }) =>
    append(parent, (id, order) => agent(id, "working", "starting", { name: "agent", parent, order, status: statusAt(Date.now(), "working", "starting", 0) }));

  // A26: a Workstream sits at the root or under a Group, as the Daemon's check_parent holds.
  const refuseNesting = (parent: string | null) => {
    if (parent !== null && find(parent).kind !== "group") throw new RpcError(CONFLICT, `Workstreams never nest: a Workstream cannot sit under ${parent}`);
  };

  app.handlers["rail.createWorkstream"] = ({ name, parent }) => {
    refuseNesting(parent);

    return append(parent, (id, order) => workstream(id, { name, parent, order }));
  };

  app.handlers["agent.createMode"] = ({ name, prompt, start_attribution }) =>
    append(null, (id, order) => {
      const made = mode(id, prompt, { name, order, status: null, attempt: null, status_revision: null, terminal_id: null });

      if (start_attribution) made.start_attribution = start_attribution;

      return made;
    });

  app.handlers["agent.setModePrompt"] = ({ id, prompt }) => {
    const target = find(id);

    if (target.kind !== "agent" || target.parent !== null) throw new RpcError(CONFLICT, "only a root Agent can hold a Mode prompt");
    changed(Object.assign(target, { mode_prompt: prompt }));

    return null;
  };

  app.handlers["rail.setAlertLevel"] = ({ id, level }) => {
    const target = find(id);

    for (const node of target.kind === "workstream" ? [target, ...descendantsOf(nodes, id)] : [target]) {
      if (isDoor(node) && (node.kind === "agent" || node.attempt !== null)) node.alert_level = level;
    }

    changed(target);

    return null;
  };

  app.handlers["rail.rename"] = ({ id, name }) => changed(Object.assign(find(id), { name }));
  app.handlers["rail.startDoor"] = ({ id }) => {
    const node = find(id);

    if (node.kind !== "workstream" || (node.terminal_id !== null && !exits.has(node.terminal_id))) throw new Error("Door is already active");
    const attempt = String(BigInt(node.attempt ?? "0") + 1n);

    return changed(Object.assign(node, { attempt, status_revision: "1", terminal_id: `t-${id}-${attempt}`, status: statusAt(Date.now(), "working", "starting", 0) }));
  };

  app.handlers["agent.restartMode"] = ({ id }) => {
    const target = find(id);

    const starter = target.parent === null ? undefined : find(target.parent);

    // A7494c: a Mode sits at the root or directly under its root starter.
    if (target.kind !== "agent" || !target.mode_prompt?.trim() || (starter !== undefined && (starter.kind !== "agent" || starter.parent !== null))) throw new RpcError(CONFLICT, "only a Mode Agent at the root or under its root starter can be restarted");
    const attempt = String(BigInt(target.attempt ?? "0") + 1n);

    return changed(Object.assign(target, { attempt, status_revision: "1", terminal_id: `t-${id}-${attempt}`, status: statusAt(Date.now(), "working", "starting", 0) }));
  };

  app.handlers["rail.move"] = async ({ id, parent, index }) => {
    // A real Daemon answers a move in a later task than the drop that sent it.
    await new Promise(resolve => setTimeout(resolve, 0));
    const moved = find(id);

    if (moved.kind === "workstream") refuseNesting(parent);
    const siblings = nodes.filter((other) => other.parent === parent && other.id !== id).sort((left, right) => left.order - right.order);
    siblings.splice(index, 0, Object.assign(moved, { parent }));
    siblings.forEach((sibling, order) => Object.assign(sibling, { order }));

    return changed(null);
  };

  const removeWorkstream = async (workstream: RailNode, scope?: "this" | "all" | null): Promise<Removal> => {
    const result: Removal = { removed: [], kept: [] };
    const descendants = (id: string): RailNode[] => nodes.filter((other) => other.parent === id).flatMap((child) => [child, ...descendants(child.id)]);
    const agentsBelow = descendants(workstream.id).filter((each) => each.kind === "agent");
    const staying = new Map<string, KeptReason>();

    for (const node of agentsBelow) {
      const finished = node.status?.kind === "done" || node.status?.kind === "error";
      const state = finished && node.worktree !== null ? await app.handlers["agent.worktreeState"]?.({ id: node.id }) : undefined;
      const reason: KeptReason | null = !finished ? "running" : state && state.ahead > 0 ? "ahead" : state?.dirty ? "dirty" : null;

      if (scope !== "all" && reason !== null) staying.set(node.id, reason);
    }

    for (const node of agentsBelow) {
      const reason = staying.get(node.id);

      if (reason === undefined) {
        result.removed.push({ id: node.id, kind: "agent", name: node.name });
      } else {
        Object.assign(node, { parent: workstream.parent, order: workstream.order + 0.5 + result.kept.length / 1000 });
        result.kept.push({ id: node.id, kind: "agent", name: node.name, reason });
      }
    }

    for (const other of descendants(workstream.id)) {
      exit((isDoor(other) ? other.terminal_id : null) ?? `t-${other.id}`);
      nodes.splice(nodes.indexOf(other), 1);
    }

    for (const todo of (await app.handlers["todo.list"]?.(null)) ?? []) {
      if (todo.home !== workstream.id) continue;

      if (todo.done || scope === "all") {
        await app.handlers["todo.delete"]?.({ operation: crypto.randomUUID(), ids: [todo.id] });
        result.removed.push({ id: String(todo.id), kind: "todo", name: todo.title });
      } else {
        await app.handlers["todo.move"]?.({ id: todo.id, home: null });
        result.kept.push({ id: String(todo.id), kind: "todo", name: todo.title, reason: "open" });
      }
    }

    for (const pad of (await app.handlers["pad.list"]?.(null)) ?? []) {
      if (pad.home !== workstream.id) continue;
      await app.handlers["pad.delete"]?.({ name: pad.name, operation: crypto.randomUUID() });
      result.removed.push({ id: pad.name, kind: "pad", name: pad.name });
    }

    nodes.splice(nodes.indexOf(workstream), 1);
    nodes.filter((other) => other.parent === workstream.parent).sort((left, right) => left.order - right.order).forEach((sibling, order) => Object.assign(sibling, { order }));
    changed(null);

    return result;
  };

  app.handlers["rail.remove"] = ({ id, scope, operation }) => {
    const node = find(id);

    if (scope === "all" && (node.kind !== "workstream" || operation != null)) throw new RpcError(-32602, "scope all requires a Workstream without an operation");

    exit((isDoor(node) ? node.terminal_id : null) ?? `t-${id}`);

    if (node.kind === "workstream") return removeWorkstream(node, scope);

    const siblings = nodes.filter((other) => other.parent === node.parent).sort((left, right) => left.order - right.order);
    const at = siblings.findIndex((other) => other.id === id);
    const children = nodes.filter((other) => other.parent === id).sort((left, right) => left.order - right.order);
    siblings.splice(at, 1, ...children.map((child) => Object.assign(child, { parent: node.parent })));
    siblings.forEach((sibling, order) => Object.assign(sibling, { order }));
    nodes.splice(nodes.indexOf(node), 1);

    return changed(null);
  };

  // D8: a fixed result, as the Daemon would sample it, for every running node.
  app.handlers["project.resources"] = ({ id }) => {
    const index = nodes.filter((node): node is DoorNode => isDoor(node) && !!node.status && node.status.kind !== "done").findIndex((node) => node.id === id);
    const node = nodes.find((candidate) => candidate.id === id);

    if (index < 0 || !node || !isDoor(node)) throw new RpcError(NOT_FOUND, "not found: a running Agent");

    return { id, memory_bytes: 412e6 + index * 1e6, cpu_percent: 18, disk_bytes: node.worktree ? 2.1e9 : null };
  };

  app.handlers["terminal.resize"] = () => null;
  app.handlers["terminal.snapshot"] = ({ id }) => {
    if (!owned.has(id) && !nodes.some((node) => isDoor(node) && node.terminal_id === id)) throw new RpcError(NOT_FOUND, `not found: terminal ${id}`);

    const chunks = outputBytes.get(id) ?? [];
    const bytes = new Uint8Array(outputOffsets.get(id) ?? 0);
    let at = 0;

    for (const chunk of chunks) {
      bytes.set(chunk, at);
      at += chunk.length;
    }

    return { cols: 100, rows: 30, after: at, data: toBase64(bytes) };
  };

  app.handlers["terminal.catchUp"] = async ({ id, incarnation, after }) => {
    const snapshot = await app.handlers["terminal.snapshot"]!({ id });
    const current = `seed-${PROJECT.path}-${id}`;

    if (incarnation !== current || after > snapshot.after) {
      return { kind: "gap", id, incarnation: current, from: 0, after: snapshot.after };
    }

    return { kind: "contiguous", id, incarnation: current, from: after, after: snapshot.after, data: toBase64(fromBase64(snapshot.data).subarray(after)) };
  };

  app.handlers["terminal.write"] = () => null;
  app.handlers["terminal.kill"] = (terminalId) => {
    exit(terminalId.id);

    return null;
  };

  app.handlers["agent.stop"] = ({ id }) => {
    const node = findDoor(id);

    if (node.terminal_id === null) return null;

    exit(node.terminal_id);
    Object.assign(node, { terminal_id: null, status: statusAt(Date.now(), "done", "stopped", 0), status_revision: String(BigInt(node.status_revision ?? "0") + 1n) });

    return changed(null);
  };

  const write = (terminalId: string, text: string) => {
    const bytes = new TextEncoder().encode(text);
    const offset = outputOffsets.get(terminalId) ?? 0;

    outputOffsets.set(terminalId, offset + bytes.length);
    outputBytes.set(terminalId, [...(outputBytes.get(terminalId) ?? []), bytes]);
    app.emitBytes(terminalId, bytes);
  };

  if (withBubbles) {
    // U164's observer: an Agent with one running and one exited Run, a Workstream's Terminal, and the densest case, eight Runs.
    owned.set("101", { owner: "runner", title: "cargo test" });
    owned.set("102", { owner: "runner", title: "tail -f build.log" });
    exits.set("102", 0);
    owned.set("103", { owner: "first-workstream", title: "zsh" });

    for (let index = 0; index < 8; index += 1) owned.set(`${110 + index}`, { owner: "dense", title: index === 0 ? "a-run-named-with-sixty-characters-so-that-the-header-has-to-clip-it" : `run ${index}` });

    ownedCount = 20;
    afterFirstLoad(app, () => {
      for (const id of ["101", "103"]) write(id, `${id} ready\r\n`);
      write("110", `${"x".repeat(200)}\r\n`);
    });
  }

  let failure: { error: RpcError; method: RpcMethodName } | null = null;
  const rpc = app.rpc;
  app.rpc = async (method, params) => {
    if (failure?.method === method) {
      const failing = failure.error;
      failure = null;
      throw failing;
    }

    return rpc(method, params);
  };

  return {
    app,
    emit: (event) => app.emit(event),
    actAs: (actor) => {
      maker = actor;
    },
    setStatus: (id, kind, label) => {
      const status = statusAt(Date.now(), kind, label, 0);
      const door = findDoor(id);
      door.status = status;
      const status_revision = String(BigInt(door.status_revision ?? "0") + 1n);
      door.status_revision = status_revision;
      send({ name: "agent.status", data: { attempt: door.attempt ?? "1", status_revision, id, status } });
    },
    writeOutput: (terminalId, text) => {
      write(terminalId, text);
    },
    refusal: (code, message) => new RpcError(code, message),
    failNext: (code, message, method) => {
      if (!(method in CONTRACT.methods)) throw new Error(`failNext: ${String(method)} is no Daemon method`);

      failure = { error: new RpcError(code, message), method };
    },
  };
};

/** Runs `action` once the App has subscribed and its first reads have settled. */
const afterFirstLoad = (app: FakeApp, action: () => void) => {
  const subscribe = app.subscribe;
  app.subscribe = async (listener, params) => {
    const head = await subscribe(listener, params);
    setTimeout(action, 0);

    return head;
  };
};

/** A fake App on a Daemon holding the named seed; `now` is the clock the Statuses are measured from. */
export const seedApp = (name: SeedName, now: number): Controls => {
  const app = createFakeApp();

  if (name === "first-run-five") app.recentProjects = async () => ["/repos/roundup", "/repos/payments-api", "/repos/notes", "/repos/site", "/repos/tools"];

  if (name === "first-run-missing-binary") app.claudeBinary = async () => null;

  const tree = (name === "tree-40" || name === "selection" || name === "import-candidates") ? nestedTree(now) : cyclingAgents(now, 10, () => null);

  const nodes = name.startsWith("first-run") || name === "empty-project"
    ? []
    : name === "context-bar"
      ? contextBarAgents(now)
    : name === "earlier-run"
      ? [agent("earlier-agent", "done", "finished", { name: "earlier agent", overview: { program: "Claude Code", id: "earlier-session", name: "Recipe notebook", used: 84000, limit: 200000, card: { intent: "Collect household recipes", facts: ["Recipes stay local"], outcome: "Notebook saved" } }, terminal_id: null, status: statusAt(now, "done", "finished", 0) })]
      : name === "resources"
      ? [
        agent("worktree-agent", "working", "building", { name: "worktree agent", status: statusAt(now, "working", "building", 1), worktree: { path: "/p/.roundup/worktree-agent", branch: "roundup/worktree-agent", adopted: false, base: "main" } }),
        agent("bare-agent", "idle", "idle", { name: "bare agent", order: 1, status: statusAt(now, "idle", "idle", 2) }),
        agent("finished-agent", "done", "finished", { name: "finished agent", order: 2, terminal_id: null, status: statusAt(now, "done", "finished", 3) }),
      ]
      : name === "door-report"
      ? [
        door("r1", "working", "working", { name: "workstream-1" }),
        agent("c1", "working", "working", { name: "child", parent: "r1", work: { kind: "work", ask: "Give a short tour of the repo and say where the build starts, which tests run on a push and what a change must pass before it merges", limits: ["touch main", "skip tests", "edit contracts"] } }),
      ]
      : name === "bubbles"
        ? [
          workstream("first-workstream", { name: "first workstream" }),
          agent("runner", "working", "running tests", { name: "runner", parent: "first-workstream", status: statusAt(now, "working", "running tests", 2) }),
          agent("dense", "working", "eight Runs", { name: "dense", parent: "first-workstream", order: 1, status: statusAt(now, "working", "eight Runs", 1) }),
        ]
      : name === "door-stopped"
      ? [door("first-workstream", "done", "finished", { name: "first workstream", waiting: 3, status: statusAt(now, "done", "finished", 0) })]
      : tree;

  if (name === "selection") nodes.splice(0, nodes.length, ...nodes.filter(node => ["backend", "payments", "migrate", "agent-1"].includes(node.id)));

  if (name === "menu-bar-10") {
    nodes.splice(0, nodes.length, door("menu-door", "needs-you", "Which revision?", { name: "Review the published revision 🌿" }),
      ...cyclingAgents(now, 4, () => null).map(node => ({ ...node, name: `日本語 👩🏽‍💻 ${node.name} ${"long name ".repeat(5).trimEnd()}` })));
  }

  const controls = installDaemon(app, nodes, now, name === "tree-40" || name === "selection" || name === "conflict" || name === "import-candidates", name === "bubbles", name === "import-candidates");
  app.opened.project = name.startsWith("first-run") ? null : PROJECT;

  // U7499b: an empty read record, so the seed's Pads are unread and list above the folds; only a Project with no record counts them read.
  padReadStorage(PROJECT.path).write({});

  if (name === "menu-bar-10") {
    app.of(PROJECT.path);

    const background = app.add("/Users/you/background");
    installDaemon(app.of(background.path), cyclingAgents(now, 5, () => null), now, false);
  }

  if (name === "tree-40") {
    // U3744, U3745: a cap of 3 and the first Workstream whose Door never started waiting for a slot.
    const waiting = nodes.find(node => node.kind === "workstream" && node.attempt === null);

    app.handlers["project.get"] = () => ({ worktrees: { on: false, check: null }, mcp: { on: true }, workstreamCap: 3, machine: null, models: { roles: [] } });
    app.handlers["agent.worktreeState"] = () => ({ ahead: 3, behind: 0, dirty: false, ci: { state: "passed", stale: false }, pr: { number: 7205, stale: false } });
    app.handlers["workstream.queue"] = () => ({ running: 3, cap: 3, entries: waiting ? [{ workstream: waiting.id, start: { kind: "queued" } }] : [] });
  }

  if (name === "tabs-8") {
    // U184's observer: eight Projects, a needs-you Agent in the second and an error in the eighth.
    const marked = new Map<number, Kind>([[2, "needs-you"], [8, "error"]]);

    for (let index = 2; index <= 8; index += 1) {
      const kind = marked.get(index) ?? "working";
      const label = `${kind} label`;
      const project = app.add(`/Users/you/project-number-${index}`);

      installDaemon(app.of(project.path), [agent(`p${index}-agent`, kind, label, { status: statusAt(now, kind, label, 1) })], now, false);
    }
  }

  if (name === "note-queue") {
    // U3780's observer: the densest queue, a long multi-line note, an unbreakable word, non-Latin text and a pending note from another Agent.
    const from = { kind: "user", id: "user", parent: null } as const;
    const base = { to: "agent-4", kind: "note", replyTo: null, reason: null, status: "pending" } as const;

    const queued: Message[] = [
      { ...base, id: 1, from, body: `${"A very long first line that cannot fit one row of the narrowest pane ".repeat(4)}\nand a second line`, at: now },
      { ...base, id: 2, from, body: "x".repeat(120), at: now },
      { ...base, id: 3, from, body: "メモ: 次のステップで確認してください", at: now },
      { ...base, id: 4, from: { kind: "agent", id: "agent-2", parent: null }, body: "Shall I rebase onto main first?", at: now },
    ];

    let next = 5;

    app.handlers["message.list"] = () => queued;
    app.handlers["message.send"] = ({ to, kind, body, replyTo }) => {
      const sent = { ...base, to, kind, body, replyTo, id: next++, from, at: now };

      queued.push(sent);
      controls.emit({ actor: USER, name: "message.sent", data: sent });

      return sent;
    };
  }

  if (name === "resources") {
    // U408's observer: the densest case, 999.9 GB, 1600% and 12.3 TB, for the Agent with a Worktree.
    const dense = { memory_bytes: 999.9e9, cpu_percent: 1600, disk_bytes: 12.3e12 };

    app.handlers["project.resources"] = ({ id }) => id === "worktree-agent" ? { id, ...dense } : { id, memory_bytes: 5e6, cpu_percent: 0, disk_bytes: null };
  }

  if (name === "daemon-exits") afterFirstLoad(app, () => app.exitDaemon({ code: 1 }));

  if (name === "conflict") {
    // U26: the next call after the App has loaded fails, whatever its method, and the one after succeeds.
    const rpc = app.rpc;
    let armed = false;

    app.rpc = async (method, params) => {
      if (!armed) return rpc(method, params);

      armed = false;
      throw new RpcError(CONFLICT, "name already taken");
    };

    afterFirstLoad(app, () => {
      armed = true;
    });
  }

  return controls;
};
