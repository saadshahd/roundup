import { failureDetails, plainFailure } from "../../app/refusalCopy";
import { hasConversation, isDoor, isYolo } from "../../state/doorNode";
import { alertLevel } from "../alertLevel";
import type { createCopyFeedback } from "../../ui/CopyButton";
import type { ConnectedProject } from "../../state/connectedProject";
import { copy } from "../copy";
import { createSignal, flush } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { failureOf } from "../../app/failureOf";
import { applying } from "../../app/pending";
import type { AppSeam } from "../../app/seam";
import { isRunning, type ExitState, type RailState } from "../../state/rail";
import type { QueueView } from "../../state/queue";
import type { createPhoneView } from "../../state/phone";
import { goesLine, staysLine, judgeRemoval } from "./removal";
import { isMode } from "../layout";
import { descendantsOf, railOrder } from "../../state/railTopology";
import { isNotFound, railCommand } from "../railCommands";
import type { Known, Removal } from "./removal";
import { contextMenu, linkEntries } from "../../ui/contextMenu";
import type { MenuEntry } from "../../ui/contextMenu";
import { offered } from "./entries";
import { createModeRestart } from "./modeRestart";
import { createAgentRestart } from "./agentRestart";
import type { Candidate } from "./entries";

/** Runs as the rows leave; what it returns, if anything, undoes it when the removal fails and the rows return. */
export type Removed = () => (() => void) | void;

/** What the Rail's confirm is about, with the data its answer needs. A removal's consequences are read before anything is asked. */
export type Confirming =
  | { kind: "stop"; node: RailNode; exit: ExitState | null }
  /** U7191b: Restart of a Door that is mid-turn asks as Stop does. */
  | { kind: "restart"; node: RailNode; exit: ExitState | null }
  /** U367: `removal` is what removing a Workstream goes and stays, `"reading"` while it is read; an Agent has none. */
  | { kind: "remove"; node: RailNode; exit: ExitState | null; removal: Removal | "reading" | null; losses: string[]; removed?: Removed | undefined }
  | { kind: "reading-selection" }
  | { kind: "remove-selection"; nodes: [RailNode, ...RailNode[]]; summary: string; removed: Removed };

type Removing = Extract<Confirming, { kind: "remove" }>;

type Selecting = Extract<Confirming, { kind: "remove-selection" }>;

type RailMenuDeps = {
  app: AppSeam;
  rail: RailState;
  onFailure: (message: string, item?: string, details?: string | null) => void;
  acknowledge: (item: string) => void;
  storage: ConnectedProject["drafts"];
  rename: (id: string) => void;
  queue: QueueView;
  phone: ReturnType<typeof createPhoneView>;
  extra: (node: RailNode) => MenuEntry[];
  feedback: (id: string) => ReturnType<typeof createCopyFeedback> | undefined;
  known: () => Known | null;
  projects?: () => readonly { path: string; name: string; move: (node: RailNode) => void }[];
  machines?: () => readonly string[];
};

/** The `rail.remove` call a confirmed removal makes: "all" is a Workstream's U4461 scope; no call carries a choice about a folder (AF8717a). */
const removeParams = ({ node: { id } }: Removing, scope: "this" | "all") => scope === "all" ? { id, scope } : { id };

const needsConfirmation = (node: RailNode, exit: ExitState | null) =>
  isDoor(node) && isRunning(node, exit) &&
  (node.status?.kind === "working" || node.status?.kind === "needs-you" || node.status?.kind === "blocked");

/** H7200f: an Agent that is idle or needs you may be handed off; a Door never is. */
const canHandOff = (node: RailNode, exit: ExitState | null) =>
  node.kind === "agent" && exit === null && (node.status?.kind === "idle" || node.status?.kind === "needs-you");

/** H7200f, H7200g: the user's own `/handoff`, typed into the Agent; the Agent then calls `agent.handoff` itself. An Agent that turned working sends nothing, and a `waiting` reply is shown as the same failure. */
const handOff = async ({ app, rail }: Pick<RailMenuDeps, "app" | "rail">, node: RailNode) => {
  const refuse = () => {
    rail.commandFailure.show(copy.handOffWorking, node.id, "rail", null, false);
  };

  const current = rail.nodes.find(each => each.id === node.id) ?? node;

  if (current.kind === "agent" && current.status?.kind === "working") {
    refuse();

    return;
  }

  const outcome = await railCommand(rail, { item: node.id, call: () => app.rpc("agent.prompt", { id: node.id, text: "/handoff" }) });

  if (outcome.kind === "applied" && outcome.value.waiting === true) refuse();
};

/** PH8, PH9: No phone access on any node, and Disconnect phone on an Agent a phone has open. */
const phoneEntries = (phone: RailMenuDeps["phone"], node: RailNode): Candidate[] => {
  const phoneId = node.kind === "agent" ? phone.lookOf(node.id)?.phone : undefined;

  return [
    { id: "no-phone-access", label: copy.noPhoneAccess, checked: phone.hidden(node.id), run: async () => { await phone.setHidden(node.id, !phone.hidden(node.id)); } },
    { when: phoneId !== undefined, id: "disconnect-phone", label: copy.disconnectPhone, run: async () => { if (phoneId !== undefined) await phone.disconnect(phoneId); } },
  ];
};

type DayDeps = Pick<RailMenuDeps, "app" | "rail" | "onFailure" | "acknowledge">;

/** PU7: one call with the row's id or scope, typing nothing into any Agent; a failure shows as any row action's. */
const dayCall = ({ onFailure, acknowledge }: DayDeps, node: RailNode, call: () => Promise<void>) => async () => {
  const failed = await failureOf(call);

  if (failed === null) acknowledge(node.id);
  else onFailure(failed, node.id);
};

/** PU7: an exited Agent offers Pick up; a Workstream offers Call it a day while a live Agent is under it, Pick up while an exited one is. */
const dayEntries = (deps: DayDeps, node: RailNode): Candidate[] => {
  const scoped = node.kind === "workstream";
  const agents = scoped ? descendantsOf(deps.rail.nodes, node.id).filter(each => each.kind === "agent") : node.kind === "agent" ? [node] : [];
  const live = agents.some(each => isRunning(each, deps.rail.exitOf(each)));
  const exited = agents.some(each => !isRunning(each, deps.rail.exitOf(each)));

  return [
    { when: scoped && live, id: "call-it-a-day", label: copy.callItADay, run: dayCall(deps, node, async () => { await deps.app.rpc("agent.callItADay", { scope: node.id }); }) },
    { when: exited, id: "pick-up", label: copy.pickUp, run: dayCall(deps, node, async () => { await deps.app.rpc("agent.pickUp", { id: scoped ? null : node.id, scope: scoped ? node.id : null }); }) },
  ];
};

/** IA8643d: the row and its children leave now, whatever the Daemon runs before it answers. */
const hiddenBy = (current: Removing) => [current.node.id, ...(current.removal && current.removal !== "reading" ? current.removal.removedIds : [])];

/** An Agent as the user sees it: a run with a status; a plain terminal has none. */
const isAgentRow = (node: RailNode) => node.kind === "agent" && node.status !== null;

/** U4461: what a Workstream's or a terminal's removal stops; an Agent's removal asks nothing (AF8717a). */
const lossesOf = (rail: RailMenuDeps["rail"], chosen: readonly RailNode[]) => chosen.filter(node => !isAgentRow(node)).flatMap(node =>
  (isDoor(node) && node.terminal_id !== null && rail.exitOf(node) === null) || rail.terminals().some(t => t.running && t.owner === node.id) ? [copy.removeProcessLoss(node.name)] : []);

const projectEntry = (node: RailNode, projects: RailMenuDeps["projects"]): Candidate => {
  const others = node.kind === "extension" || node.kind === "group" || isMode(node) ? [] : projects?.() ?? [];

  return { when: others.length > 0, id: "move-to-project", label: copy.moveToProject, children: others.map(project => ({ id: `move-to-project:${project.path}`, label: project.name, run: () => project.move(node) })) };
};

const CLAUDE_CODE = "claude-code";

const machineEntries = ({ app, rail }: Pick<RailMenuDeps, "app" | "rail">, node: RailNode, machines: RailMenuDeps["machines"]): Candidate[] => {
  if (node.kind !== "agent" || node.worktree === null || !node.has_conversation || (node.engine !== null && node.engine !== CLAUDE_CODE)) return [];
  const here = node.machine ?? null;
  const targets = [...(here === null ? [] : [null]), ...(machines?.() ?? []).filter(name => name !== here)];

  return targets.map(machine => ({ id: `move-to-machine:${machine ?? ""}`, label: copy.moveToMachine(machine ?? copy.thisMac), run: async () => { await railCommand(rail, { item: node.id, call: () => app.rpc("agent.move", { id: node.id, machine }) }); } }));
};

export const createRailMenu = ({ app, rail, onFailure, acknowledge, storage, rename, queue, phone, extra, feedback, known, projects, machines }: RailMenuDeps) => {
  const [state, setState] = createSignal<Confirming | null>(null);
  let removingSelection = false;
  const { restart } = createAgentRestart(app, rail, onFailure);
  const refused = (error: Error, id: string) => onFailure(plainFailure(error), id, failureDetails(error));
  const { restartMode, restartRow, playRow, restartPending } = createModeRestart(app, rail, (node, exit) => requestRestart(node, exit));

  const close = () => setState(null);

  /** U2694g: pointer menus address their row without activating it. */
  const open = (node: RailNode, exit: ExitState | null, x: number, y: number, removed?: Removed) => contextMenu(app, entries(node, exit, removed), x, y);

  /** One stop path: the menu's item, the Rail's icon and the confirm's answer all end here. */
  const stopNow = (node: RailNode) => {
    close();
    // U5991a: the row shows stopped now; the Daemon's reply or failure lifts the pending change.
    void railCommand(rail, { item: node.id, draw: () => rail.drawExit(node.id, { kind: "signal" }), call: () => app.rpc("agent.stop", { id: node.id }), terminals: true });
  };

  /** U428, U7191b: Stop and Restart end the run, so a `working`, `needs-you` or `blocked` Agent asks first and any other Agent acts at once. */
  const askFirst = (kind: "stop" | "restart", now: (node: RailNode) => void | Promise<void>) => (node: RailNode, exit: ExitState | null) => {
    if (state() !== null) return;

    if (needsConfirmation(node, exit)) setState({ kind, node, exit });
    else void now(node);
  };

  /** U7191a: Restart resumes the same conversation in the mode it ran in, through the one `agent.resume` path. */
  const restartNow = (node: RailNode) => {
    close();

    return restart(node, isYolo(node) ? "yolo" : "normal");
  };

  /** U428: the Rail's stop icon. */
  const requestStop = askFirst("stop", stopNow);
  const requestRestart = askFirst("restart", restartNow);

  const remove = async (current: Removing, scope: "this" | "all") => {
    const id = current.node.id;

    const lift = rail.hide(hiddenBy(current));
    close();
    const result = await applying(() => app.rpc("rail.remove", removeParams(current, scope)));

    if (result.kind === "refused") {
      lift();

      if (isNotFound(result.error)) await rail.refresh();
      else refused(result.error, id);

      return;
    }

    if (result.kind === "pending") rail.keepAsked(id, { kind: "remove" });
    else current.removed?.();
    await rail.refresh().finally(lift);
    acknowledge(id);
  };

  /** U5991a: the rows leave at once; the call, its receipt and a failure's return of the rows follow in the queue. */
  const removeAtOnce = (current: Removing | Selecting, leaving?: string[]) => {
    const nodes: [RailNode, ...RailNode[]] = current.kind === "remove" ? [current.node] : current.nodes;
    const ids = nodes.map(node => node.id), row = nodes[0].id;
    const putBack = current.removed?.();
    const lift = rail.hide(leaving ?? ids);
    close();

    void storage.undo.removeRailSelection(ids, nodes.map(node => node.name).join(", "), "rail").then(async done => {
      if (done) {
        rail.keepRemoved(leaving ?? ids);
        await rail.refresh();
        lift();
        acknowledge(row);
      } else {
        // The row returns first: a failure line about a row the Rail does not show would clear itself.
        lift();
        const failure = storage.undo.failure();

        // A row the Daemon no longer holds leaves with this read, and no line is said about it.
        await rail.refresh();
        putBack?.();

        if (failure) onFailure(failure, row);
      }
    });
  };

  const judge = async (current: Removing) => {
    // An Agent's folder is saved by the Daemon: nothing is read and nothing is asked (AF8717a).
    if (isAgentRow(current.node)) return removeAtOnce({ ...current, removal: null });

    setState(current);
    // The confirm opens now: the read below ends it with a question or a clean removal.
    flush();
    const removal = current.node.kind === "workstream" ? await judgeRemoval(app, rail.nodes, current.node.id, new Set(), known()) : null;

    if (state() !== current) return;

    const losses = lossesOf(rail, [current.node, ...rail.nodes.filter(node => removal?.removedIds.includes(node.id))]);

    if (losses.length || removal?.unread.length || (removal !== null && staysLine(removal) !== null)) {
      setState({ ...current, removal, losses });

      return;
    }

    // Clean: the Workstream and what goes with it leave now; Agents that stay keep their rows.
    removeAtOnce({ ...current, removal }, [current.node.id, ...(removal?.removedIds ?? [])]);
  };

  /** Menu and key capture the same row before consequence judgement. */
  const requestRemove = (node: RailNode, exit: ExitState | null, removed?: Removed) => {
    if (state() !== null) return;
    void judge({ kind: "remove", node: { ...node }, exit, removal: "reading", losses: [], removed });
  };

  const removeSelection = async (current: Selecting) => {
    if (removingSelection) return;

    removingSelection = true;
    const ids = current.nodes.map(node => node.id);
    const row = current.nodes[0].id;
    close();

    try {
      const result = await applying(() => app.rpc("rail.removeSelection", { ids }));

      if (result.kind === "refused") {
        refused(result.error, row);

        return;
      }

      if (result.kind === "pending") {
        for (const id of ids) rail.keepAsked(id, { kind: "remove" });
      } else current.removed();

      acknowledge(row);
    } finally { removingSelection = false; }
  };

  const requestRemoveSelection = async (nodes: RailNode[], removed: Removed) => {
    if (state() !== null || removingSelection) return;
    const ids = new Set(nodes.map(node => node.id));
    const [first, ...rest] = nodes.map(node => ({ ...node }));

    if (!first) return;
    const chosen: Selecting["nodes"] = [first, ...rest];
    const reading: Confirming = { kind: "reading-selection" };
    setState(reading);

    const tree = rail.nodes;
    const lists = known();
    const judgments = await Promise.all(chosen.flatMap(node => node.kind === "workstream" ? [judgeRemoval(app, tree, node.id, ids, lists).then(removal => ({ node, removal }))] : []));
    const affected = new Set([...chosen.map(node => node.id), ...judgments.flatMap(({ removal }) => removal.removedIds)]);

    const losses = lossesOf(rail, railOrder(rail.nodes).filter(node => affected.has(node.id)));

    const summary = [chosen.map(node => node.name).join("\n"), ...judgments.flatMap(({ node, removal }) => [goesLine(removal, node.name), staysLine(removal), ...removal.unread.map(list => copy.listUnread(list))]), ...losses].filter(Boolean).join("\n");
    const stillUnread = judgments.flatMap(({ removal }) => removal.unread);

    if (state() !== reading) return;

    // AF8717a: a selection that loses nothing the user could not undo asks nothing.
    if (losses.length === 0 && stillUnread.length === 0 && judgments.every(({ removal }) => !staysLine(removal))) return removeAtOnce({ kind: "remove-selection", nodes: chosen, removed, summary });
    setState({ kind: "remove-selection", nodes: chosen, removed, summary });
  };

  /** The answer to the open confirm: each kind of question has its own call. */
  const confirm = (scope: "this" | "all") => {
    const current = state();

    if (current === null) return;

    switch (current.kind) {
      case "stop": return stopNow(current.node);
      case "restart": return restartNow(current.node);
      case "remove": return remove(current, scope);
      case "remove-selection": return removeSelection(current);
      case "reading-selection": return;
    }
  };

  /** A5214a: `agent.makeWorkstream`; the row then shows as a Workstream, or the Daemon's message shows. */
  const makeWorkstream = (node: RailNode) => {
    close();

    return railCommand(rail, { item: node.id, call: () => app.rpc("agent.makeWorkstream", { id: node.id }), terminals: true });
  };

  const alertsEntry = (node: RailNode): MenuEntry => ({
    id: "alerts", label: copy.alerts,
    children: (["all", "default", "quiet"] as const).map(level => ({
      id: `alerts:${level}`, label: copy.alertLevels[level], checked: alertLevel(rail.nodes, node) === level,
      run: async () => {
        await railCommand(rail, { item: node.id, call: async () => {
          const ping = await app.rpc("daemon.ping", null);

          await app.rpc("rail.setAlertLevel", { project: ping.project, id: node.id, level });
        } });
      },
    })),
  });

  const renameEntry = (node: RailNode): MenuEntry => ({ id: "rename", label: copy.rename, shortcut: copy.renameChord, run: () => rename(node.id) });

  /** A queued row offers the Queue's own choices; each is one call, and a failure shows as any row action's. */
  const queuedEntries = (node: RailNode, { place, of }: { place: number; of: number }): Candidate[] => {
    const call = (run: () => Promise<void>) => async () => {
      const failed = await failureOf(run);

      if (failed === null) acknowledge(node.id);
      else onFailure(failed, node.id);

      await queue.refresh();
    };

    return [
      { id: "start-now", label: copy.startNow, run: call(async () => { await app.rpc("workstream.startNow", { workstream: node.id }); }) },
      { id: "dequeue", label: copy.takeOutOfQueue, run: call(async () => { await app.rpc("workstream.dequeue", { workstream: node.id }); }) },
      { when: place > 1, id: "move-up", label: copy.moveUp, run: call(async () => { await app.rpc("workstream.queueMove", { workstream: node.id, index: place - 2 }); }) },
      { when: place < of, id: "move-down", label: copy.moveDown, run: call(async () => { await app.rpc("workstream.queueMove", { workstream: node.id, index: place }); }) },
    ];
  };

  const lifecycleEntries = (node: RailNode, exit: ExitState | null): Candidate[] => {
    const running = isRunning(node, exit);

    return [
      renameEntry(node), ...dayEntries({ app, rail, onFailure, acknowledge }, node),
      { when: hasConversation(node) || isMode(node), id: "restart", label: copy.restart, shortcut: isMode(node) ? "R" : undefined, run: () => { if (isMode(node)) restartRow(node.id); else requestRestart(node, exit); } },
      { when: isYolo(node) && !isMode(node) && running, id: "normal", label: copy.startNormal, run: () => restart(node, "normal") },
      // A5213: the Daemon takes `mode` for a live row, or an exited one holding a saved conversation.
      { when: !isYolo(node) && (running || (isDoor(node) && node.can_resume)), id: "yolo", label: copy.startYolo, run: () => restart(node, "yolo") },
      { when: canHandOff(node, exit), id: "hand-off", label: copy.handOff, run: () => handOff({ app, rail }, node) },
      { when: running, id: "stop", label: copy.stop, run: () => requestStop(node, exit) },
    ];
  };

  /** U2694b: a row's items in the table's order; a Group (a Workstream with no Agent at it) offers Rename and the extras only. */
  const entries = (node: RailNode, exit: ExitState | null, removed?: Removed): MenuEntry[] => {
    if (node.kind === "extension" || node.kind === "group") return offered([renameEntry(node), ...(node.kind === "group" ? phoneEntries(phone, node) : []), ...extra(node)]);
    const remove: MenuEntry = { id: "remove", label: copy.remove, shortcut: "⇧⌘⌫", run: () => requestRemove(node, exit, removed) };
    const queued = node.kind === "workstream" ? queue.entryOf(node.id) : null;

    if (queued || (node.kind === "workstream" && node.attempt === null)) return offered([...(queued ? queuedEntries(node, queued) : []), ...(node.kind === "workstream" ? dayEntries({ app, rail, onFailure, acknowledge }, node) : []), projectEntry(node, projects), ...phoneEntries(phone, node), ...extra(node), alertsEntry(node), remove]);

    return offered([
      ...lifecycleEntries(node, exit),
      alertsEntry(node), projectEntry(node, projects), ...machineEntries({ app, rail }, node, machines),
      ...phoneEntries(phone, node),
      ...extra(node),
      ...linkEntries(app, { kind: node.kind, id: node.id }, rail.nodes, (candidate) => isRunning(candidate, rail.exitOf(candidate)), (message) => onFailure(message, node.id), () => acknowledge(node.id), feedback(node.id)),
      remove,
    ]);
  };

  return {
    confirming: state,
    open,
    close,
    confirm,
    requestRemove,
    requestRemoveSelection,
    restartMode,
    restartRow, playRow,
    makeWorkstream,
    restartPending,
    requestStop,
    requestRestart,
    isRunning,
  };
};

export type RailMenuModel = ReturnType<typeof createRailMenu>;
