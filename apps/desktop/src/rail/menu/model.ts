import { failureDetails, plainFailure } from "../../app/refusalCopy";
import { hasConversation, isDoor, isYolo } from "../../state/doorNode";
import { alertLevel } from "../alertLevel";
import type { ConnectedProject } from "../../state/connectedProject";
import { copy } from "../copy";
import { createSignal, flush } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { failureOf } from "../../app/failureOf";
import { applying } from "../../app/pending";
import type { AppSeam } from "../../app/seam";
import { refuseFailedPickUps } from "../dayResult";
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
import { extensionEntry, offered } from "./entries";
import { createModeRestart } from "./modeRestart";
import { createAgentRestart } from "./agentRestart";
import type { Candidate } from "./entries";
import { arranged } from "./arrange";
import { createEngineEntries } from "./engineEntries";

export type Removed = () => (() => void) | void;

export type Confirming =
  | { kind: "stop"; node: RailNode; exit: ExitState | null }
  | { kind: "restart"; node: RailNode; exit: ExitState | null }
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
  known: () => Known | null;
  projects?: () => readonly { path: string; name: string; move: (node: RailNode) => void }[];
  machines?: () => readonly string[];
  tell?: (id: string, words: string) => void;
  hold?: (id: string, words: string) => () => void;
};

const removeParams = ({ node: { id } }: Removing, scope: "this" | "all") => scope === "all" ? { id, scope } : { id };

const needsConfirmation = (node: RailNode, exit: ExitState | null) =>
  isDoor(node) && isRunning(node, exit) &&
  (node.status?.kind === "working" || node.status?.kind === "needs-you" || node.status?.kind === "blocked");

const canHandOff = (node: RailNode, exit: ExitState | null) =>
  node.kind === "agent" && exit === null && (node.status?.kind === "idle" || node.status?.kind === "needs-you");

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

type CallDeps = Pick<RailMenuDeps, "app" | "rail" | "onFailure" | "acknowledge"> & { tell: NonNullable<RailMenuDeps["tell"]> };

const toggleYolo = (restart: ReturnType<typeof createAgentRestart>["restart"], tell: CallDeps["tell"], node: RailNode) => {
  const on = !isYolo(node);

  return restart(node, on ? "yolo" : "normal", () => tell(node.id, on ? copy.yoloOn : copy.yoloOff));
};

const reported = ({ onFailure, acknowledge }: CallDeps, node: RailNode, call: () => Promise<void>) => async () => {
  const failed = await failureOf(call);

  if (failed === null) acknowledge(node.id);
  else onFailure(failed, node.id);
};

const phoneEntries = (deps: CallDeps, phone: RailMenuDeps["phone"], node: RailNode): Candidate[] => {
  const phoneId = node.kind === "agent" ? phone.lookOf(node.id)?.phone : undefined;

  return [
    { when: phone.hiddenKnown(), id: "no-phone-access", label: copy.phoneAccess, checked: !phone.hidden(node.id), run: reported(deps, node, async () => { const off = !phone.hidden(node.id); await phone.setHidden(node.id, off); deps.tell(node.id, off ? copy.phoneOff : copy.phoneOn); }) },
    { when: phoneId !== undefined, id: "disconnect-phone", label: copy.disconnectPhone, run: reported(deps, node, async () => { if (phoneId !== undefined) await phone.disconnect(phoneId); }) },
  ];
};

const dayEntries = (deps: CallDeps, node: RailNode): Candidate[] => {
  const scoped = node.kind === "workstream";
  const agents = scoped ? descendantsOf(deps.rail.nodes, node.id).filter(each => each.kind === "agent") : node.kind === "agent" ? [node] : [];
  const live = agents.filter(each => isRunning(each, deps.rail.exitOf(each))).length;
  const exited = agents.length - live;
  const asks = agents.filter(each => each.can_call_it_a_day).length;
  const starts = agents.filter(each => each.can_pick_up).length;

  return [
    { when: scoped && asks > 0, id: "call-it-a-day", label: copy.callItADayFor(asks), run: reported(deps, node, async () => { const day = await deps.app.rpc("agent.callItADay", { scope: node.id }); deps.tell(node.id, copy.askTip(day.asked.length)); }) },
    { when: scoped ? starts > 0 : exited > 0, id: "pick-up", label: scoped ? copy.pickUpStopped(starts) : copy.pickUpFromNote, run: reported(deps, node, async () => { refuseFailedPickUps(await deps.app.rpc("agent.pickUp", { id: scoped ? null : node.id, scope: scoped ? node.id : null, engine: null }), deps.rail.nodes); }) },
  ];
};

const hiddenBy = (current: Removing) => [current.node.id, ...(current.removal && current.removal !== "reading" ? current.removal.removedIds : [])];

const isAgentRow = (node: RailNode) => node.kind === "agent" && node.status !== null;

const lossesOf = (rail: RailMenuDeps["rail"], chosen: readonly RailNode[]) => chosen.filter(node => !isAgentRow(node)).flatMap(node =>
  (isDoor(node) && node.terminal_id !== null && rail.exitOf(node) === null) || rail.terminals().some(t => t.running && t.owner === node.id) ? [copy.removeProcessLoss(node.name)] : []);

const projectEntry = (node: RailNode, projects: RailMenuDeps["projects"]): Candidate => {
  const others = node.kind === "extension" || node.kind === "group" || isMode(node) ? [] : projects?.() ?? [];

  return { when: others.length > 0, id: "move-to-project", label: copy.moveToProject, children: others.map(project => ({ id: `move-to-project:${project.path}`, label: project.name, run: () => project.move(node) })) };
};

const CLAUDE_CODE = "claude-code";

const machineEntries = ({ app, rail, tell, hold }: Pick<RailMenuDeps, "app" | "rail"> & { tell: NonNullable<RailMenuDeps["tell"]>; hold: NonNullable<RailMenuDeps["hold"]> }, node: RailNode, machines: RailMenuDeps["machines"]): Candidate[] => {
  if (node.kind !== "agent" || node.worktree === null || !node.has_conversation || (node.engine !== null && node.engine !== CLAUDE_CODE)) return [];
  const here = node.machine ?? null;
  const targets = [...(here === null ? [] : [null]), ...(machines?.() ?? []).filter(name => name !== here)];

  return targets.map(machine => ({ id: `continue-on:machine:${machine ?? ""}`, label: machine ?? copy.thisMac, run: async () => {
    const lift = hold(node.id, copy.moving);
    const outcome = await railCommand(rail, { item: node.id, call: () => app.rpc("agent.move", { id: node.id, machine }) }).finally(lift);

    if (outcome.kind === "applied") tell(node.id, copy.onMachine(machine ?? copy.thisMac));
  } }));
};

export const createRailMenu = ({ app, rail, onFailure, acknowledge, storage, rename, queue, phone, extra, known, projects, machines, tell = () => {}, hold = () => () => {} }: RailMenuDeps) => {
  const [state, setState] = createSignal<Confirming | null>(null);
  let removingSelection = false;
  const { restart } = createAgentRestart(app, rail, onFailure);
  const refused = (error: Error, id: string) => onFailure(plainFailure(error), id, failureDetails(error));
  const { restartMode, restartRow, playRow, restartPending } = createModeRestart(app, rail, (node, exit) => requestRestart(node, exit));
  const engineEntries = createEngineEntries({ app, rail }, restartMode), close = () => setState(null);

  const open = (node: RailNode, exit: ExitState | null, x: number, y: number, removed?: Removed) => contextMenu(app, arranged(entries(node, exit, removed)), x, y);

  const stopNow = (node: RailNode) => {
    close();
    void railCommand(rail, { item: node.id, draw: () => rail.drawExit(node.id, { kind: "signal" }), call: () => app.rpc("agent.stop", { id: node.id }), terminals: true });
  };

  const askFirst = (kind: "stop" | "restart", now: (node: RailNode) => void | Promise<void>) => (node: RailNode, exit: ExitState | null) => {
    if (state() !== null) return;

    if (needsConfirmation(node, exit)) setState({ kind, node, exit });
    else void now(node);
  };

  const restartNow = (node: RailNode) => {
    close();

    return restart(node, isYolo(node) ? "yolo" : "normal");
  };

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

  const removeAtOnce = (current: Removing | Selecting, leaving?: string[]) => {
    const nodes: [RailNode, ...RailNode[]] = current.kind === "remove" ? [current.node] : current.nodes;
    const ids = nodes.map(node => node.id), row = nodes[0].id;
    const putBack = current.removed?.();
    const lift = rail.hide(leaving ?? ids);
    close();

    void storage.undo.removeRailSelection(ids, nodes[0].name + (nodes.length > 1 ? copy.andMore(nodes.length - 1) : ""), "rail").then(async done => {
      if (done) {
        rail.keepRemoved(leaving ?? ids);
        await rail.refresh();
        lift();
        acknowledge(row);
      } else {
        lift();
        const failure = storage.undo.failure();

        await rail.refresh();
        putBack?.();

        if (failure) onFailure(failure, row);
      }
    });
  };

  const judge = async (current: Removing) => {
    if (isAgentRow(current.node)) return removeAtOnce({ ...current, removal: null });

    setState(current);
    flush();
    const removal = current.node.kind === "workstream" ? await judgeRemoval(app, rail.nodes, current.node.id, new Set(), known()) : null;

    if (state() !== current) return;

    const losses = lossesOf(rail, [current.node, ...rail.nodes.filter(node => removal?.removedIds.includes(node.id))]);

    if (losses.length || removal?.unread.length || (removal !== null && staysLine(removal) !== null)) {
      setState({ ...current, removal, losses });

      return;
    }

    removeAtOnce({ ...current, removal }, [current.node.id, ...(removal?.removedIds ?? [])]);
  };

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

    if (losses.length === 0 && stillUnread.length === 0 && judgments.every(({ removal }) => !staysLine(removal))) return removeAtOnce({ kind: "remove-selection", nodes: chosen, removed, summary });
    setState({ kind: "remove-selection", nodes: chosen, removed, summary });
  };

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

  const queuedEntries = (node: RailNode): Candidate[] => {
    const call = (run: () => Promise<void>) => async () => {
      const failed = await failureOf(run);

      if (failed === null) acknowledge(node.id);
      else onFailure(failed, node.id);

      await queue.refresh();
    };

    return [
      { id: "start-now", label: copy.startNow, run: call(async () => { await app.rpc("workstream.startNow", { workstream: node.id }); }) },
      { id: "dequeue", label: copy.takeOutOfQueue, run: call(async () => { await app.rpc("workstream.dequeue", { workstream: node.id }); }) },
    ];
  };

  const lifecycleEntries = (node: RailNode, exit: ExitState | null): Candidate[] => {
    const running = isRunning(node, exit);

    return [
      renameEntry(node), ...dayEntries({ app, rail, onFailure, acknowledge, tell }, node),
      { when: (hasConversation(node) && (running || node.kind !== "workstream")) || isMode(node), id: "restart", label: running ? copy.restart : copy.resume, shortcut: isMode(node) ? "R" : undefined, run: () => { if (isMode(node)) restartRow(node.id); else requestRestart(node, exit); } },
      { when: isYolo(node) ? !isMode(node) && running : running ? (node.kind === "agent" ? node.can_switch_permissions : hasConversation(node)) : isDoor(node) && node.can_resume, id: "yolo", label: copy.skipPermissions, checked: isYolo(node), run: () => toggleYolo(restart, tell, node) },
      ...engineEntries(node, run => reported({ app, rail, onFailure, acknowledge, tell }, node, run)),
      { when: canHandOff(node, exit), id: "hand-off", label: copy.handOff, run: () => handOff({ app, rail }, node) },
      { when: running, id: "stop", label: copy.stop, run: () => requestStop(node, exit) },
    ];
  };

  const entries = (node: RailNode, exit: ExitState | null, removed?: Removed): MenuEntry[] => {
    if (node.kind === "extension" || node.kind === "group") return node.kind === "extension" ? [extensionEntry(node)] : offered([renameEntry(node), ...phoneEntries({ app, rail, onFailure, acknowledge, tell }, phone, node), ...extra(node)]);
    const remove: MenuEntry = { id: "remove", label: copy.remove, shortcut: "⇧⌘⌫", run: () => requestRemove(node, exit, removed) };
    const queued = node.kind === "workstream" ? queue.entryOf(node.id) : null;

    if (queued || (node.kind === "workstream" && node.attempt === null)) return offered([...(queued ? queuedEntries(node) : []), ...(node.kind === "workstream" ? dayEntries({ app, rail, onFailure, acknowledge, tell }, node) : []), projectEntry(node, projects), ...phoneEntries({ app, rail, onFailure, acknowledge, tell }, phone, node), ...extra(node), alertsEntry(node), remove]);

    return offered([
      ...lifecycleEntries(node, exit),
      alertsEntry(node), projectEntry(node, projects), ...machineEntries({ app, rail, tell, hold }, node, machines),
      ...phoneEntries({ app, rail, onFailure, acknowledge, tell }, phone, node),
      ...extra(node),
      ...linkEntries(app, { kind: node.kind, id: node.id }, rail.nodes, (candidate) => isRunning(candidate, rail.exitOf(candidate)), (message) => onFailure(message, node.id), () => { acknowledge(node.id); tell(node.id, copy.copied); }, undefined, () => tell(node.id, copy.sent)),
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
