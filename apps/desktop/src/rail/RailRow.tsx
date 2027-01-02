import { alertLevel } from "./alertLevel";
import { NameField as NameFieldShared } from "../ui/NameField";
import { RenameMark } from "../ui/RenameShell";
import { contextMenu, openOnRelease } from "../ui/contextMenu";
import { doorStatus as doorStatusOf, isAsleep, isDoor } from "../state/doorNode";
import { useConnectedProject } from "../state/connectedProject";
import type { RailState } from "../state/rail";
import "../keys/styles.css";
import { copy } from "./copy";
import { reportsSurface } from "../reports/reportsSurface";
import { BusyButton } from "../ui/BusyButton";
import { Show, createEffect, createMemo, createSignal, lazy } from "solid-js";
import type { JSX } from "@solidjs/web";
import { IconButton } from "../ui/IconButton";
import { TreeItem } from "@ui-sdk/solid/tree";
import { RowIcons } from "./RowIcons";
import type { RowActions } from "./rows";
import { ownKeys } from "./rows";
import { createCutTitle } from "../ui/cutTitle";
import type { RailNode } from "@contracts/agent/RailNode";
import type { Kind } from "@contracts/Kind";
import { Icon } from "../ink/Icon";
import { railAge } from "../shelf/Age";
import { useDisplayNow } from "../state/clock";
import { Tip, type TriggerProps } from "../ui/Tip";
import { KindGlyph, LABELS } from "../ink/KindGlyph";
import { errorCause } from "../ink/FailureLine";
import { createMessageToast } from "../ink/messageToast";
import { isMode } from "./layout";
import { descendantsOf, isTodoGroup, isWorkstream } from "../state/railTopology";
import { rowKind, rowUnread } from "./rollup";
import { Trunks, tabStop } from "../ui/TreeView";
import type { NodeRow } from "./layout";
import type { RailTopology } from "../state/railTopology";
import { PadNeedMark, PadsControl } from "./pads/AgentPads";
import { ChangesIcon } from "../changes/ChangesIcon";
import { ownedCount } from "../changes/owned";
import { activationSource } from "../keys/registry";
import { createRowReveal } from "../ui/rowReveal";
import { UnsentNotes } from "./UnsentNotes";
import { returnTime } from "./later";
import { PrMark } from "./PrMark";
import { createRowWaits } from "./rowWaits";
import { createFitName } from "./fitName";

const NameField = (props: { node: RailNode; onCommit: (name: string) => Promise<void>; onFailure: (message: string) => void; onCancel: (restore?: boolean) => void }) =>
  <NameFieldShared object={props.node.id} name={props.node.name} surface="rail-name" plain
    commit={text => props.onCommit(text)} close={props.onCancel} fail={message => { if (message !== null) props.onFailure(copy.failed(copy.rename, message)); }} />;

const MachineIcon = (props: { node: RailNode }) => {
  const connected = useConnectedProject();
  const machine = () => props.node.kind === "agent" && props.node.status !== null ? props.node.machine : undefined;
  const state = (name: string) => connected.machines.offline(name) ? "offline" : connected.machines.away(name) ? "away" : undefined;
  const text = (name: string) => state(name) === "offline" ? copy.machineOffline : state(name) === "away" ? copy.machineAway : name;

  const place = () => props.node.kind === "agent" ? props.node.place : undefined;

  return <><Show when={place()}>{ci => <span class="action-slot row-machine" data-door>
    <Tip kind="changing" text={copy.ciMarkTip(ci().repo)}>{trigger => <span {...trigger()} class="machine-icon" role="img" aria-label={copy.ciMark}><Icon name="cloud" /></span>}</Tip>
  </span>}</Show><Show when={machine()}>{name => <span class="action-slot row-machine" data-door={state(name()) === "offline" ? undefined : ""}>
    <Tip kind="changing" text={text(name())}>{trigger => <span {...trigger()} class="machine-icon" data-offline={state(name()) === "offline" ? "" : undefined} role="img" aria-label={text(name())}><Icon name="server" /></span>}</Tip>
  </span>}</Show></>;
};

const PhoneMark = (props: { id: string; agent: boolean }) => {
  const connected = useConnectedProject();
  const look = () => connected.phone.hidden(props.id) || !props.agent ? undefined : connected.phone.lookOf(props.id);

  const open = (event: MouseEvent, phone: number) => {
    event.stopPropagation();
    // SAFETY: the handler is on the mark's button, so currentTarget is that HTMLElement.
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();

    void contextMenu(connected.app, [{ id: "disconnect-phone", label: copy.disconnectPhone, run: () => connected.phone.disconnect(phone).then(() => {}) }], box.left, box.bottom);
  };

  return <Show when={look()}>{each => <span class="action-slot" data-slot="phone">
    <IconButton aria-label={copy.openOnPhone(each().name)} class="phone-mark" {...ownKeys} onClick={event => open(event, each().phone)}><Icon name="smartphone" /></IconButton>
  </span>}</Show>;
};

const ReportsPane = lazy(() => import("../reports/ReportsPane").then(module => ({ default: module.ReportsPane })));

const ReportMark = (props: { node: RailNode }) => {
  const { drawer, project } = useConnectedProject();
  const count = () => isDoor(props.node) ? props.node.feedback_drafts : 0;

  const toggle = (event: MouseEvent) => {
    event.stopPropagation();

    const kind = reportsSurface(props.node.id);

    if (drawer.content() !== null && drawer.surface()?.kind === kind) drawer.close(activationSource(event));
    else drawer.open(() => <ReportsPane agent={props.node.id} />, activationSource(event), { kind, project: project.path });
  };

  return <span class="action-slot" data-slot="report"><Show when={count()}>{total => <IconButton aria-label={copy.reportsDrafted(total())} class="report-mark" data-count={total()} {...ownKeys} onClick={toggle}><Icon name="bug" /></IconButton>}</Show></span>;
};

type AsleepPhase = "asleep" | "waking";

const asleepPhase = (rail: Pick<RailState, "launching">, node: RailNode): AsleepPhase | null => !isAsleep(node) ? null : rail.launching(node.id) ? "waking" : "asleep";

const rowStatusLabel = (rail: Pick<RailState, "dismissed">, node: RailNode, asleep: AsleepPhase | null): string => {
  if (asleep !== null) return asleep === "waking" ? copy.waking : copy.asleep;

  const status = doorStatusOf(node);

  return status?.kind === "error" && rail.dismissed(node) ? copy.dismissedFailure(status.label) : status?.label ?? "";
};

const RowAge = (props: { since: number | undefined; until?: number | null | undefined; asleep: AsleepPhase | null }) => {
  const now = useDisplayNow(() => false);

  return <Show when={props.until} fallback={<Show when={props.asleep} fallback={<Age since={props.since} now={now()} />}>{asleep => <span class="row-age" data-asleep="">{asleep() === "waking" ? copy.waking : copy.asleepFor(railAge(props.since ?? now(), now()))}</span>}</Show>}>{until => <span class="row-age" data-until="" aria-label={copy.returnsAt(returnTime(until(), now()))}>{returnTime(until(), now())}</span>}</Show>;
};

const Age = (props: { since: number | undefined; now: number }) => {
  return <span class="row-age">{props.since === undefined ? "" : railAge(props.since, props.now)}</span>;
};

const HeavyMark = (props: { id: string }) => {
  const connected = useConnectedProject();

  const heavy = () => {
    const load = connected.loads.of(props.id);

    return load?.level === "heavy" ? load : undefined;
  };

  return <Show when={heavy()}>{load => <span class="action-slot" data-slot="load"><Tip kind="changing" text={copy.loadTip(load())}>{trigger =>
    <span {...trigger()} class="wait-icon" role="img" aria-label={copy.loadTip(load())}><Icon name="cpu" /></span>}</Tip></span>}</Show>;
};

const UnreadDot = (props: { unread: boolean; back: boolean }) =>
  <Show when={props.unread}><span class="action-slot" data-slot="unread">
    <Show when={props.back} fallback={<span class="unread-dot" data-state="" role="img" aria-label={copy.unreadResult} />}>
      <Tip kind="changing" text={copy.backFromLater}>{trigger => <span {...trigger()} class="unread-dot" data-state="" role="img" aria-label={copy.backFromLater} />}</Tip>
    </Show>
  </span></Show>;

const stepOf = (topology: RailTopology, node: RailNode) => {
  const parent = node.parent === null ? undefined : topology.nodes[topology.index.get(node.parent) ?? -1];

  return parent !== undefined && isTodoGroup(parent) && node.kind === "agent" ? node.name.replace(/^#\d+\s+/, "") : null;
};

const fullName = (node: RailNode) => node.kind === "group" && isTodoGroup(node) ? node.full_name : undefined;

const AgentCount = (props: { topology: RailTopology; id: string }) => {
  const total = () => descendantsOf(props.topology, props.id).filter(node => node.kind === "agent").length;

  return <span class="hidden-agents" data-state="count" role="img" aria-label={copy.groupHolds(total())}>{total()}</span>;
};

const LiftedCount = (props: { topology: RailTopology; id: string }) => {
  const lifted = () => descendantsOf(props.topology, props.id).length;

  return <Show when={lifted()}><span class="hidden-agents" data-state="lifted" role="img" aria-label={copy.liftedChildren(lifted())}>{copy.liftedCount(lifted())}</span></Show>;
};

const FoldControl = (props: { class: string; collapsed: boolean; hidden?: number | undefined; state?: string; onToggle: () => void }) => {
  const label = () => props.collapsed ? copy.expandHidden(props.hidden ?? 0) : copy.collapse;

  return <IconButton icon="expand" class={props.class} aria-label={label()} {...(props.state ? { tooltip: copy.foldTip(label(), props.state) } : {})} aria-expanded={props.collapsed ? "false" : "true"} {...ownKeys} onClick={event => { event.stopPropagation(); props.onToggle(); }}><Icon name={props.collapsed ? "right" : "down"} /></IconButton>;
};

const StateDot = (props: { kind: Kind; text: string; markable: boolean; onMark: (event: MouseEvent) => void; onFocusHandlers: (focus: Pick<TriggerProps, "onFocusIn" | "onFocusOut">) => void }) => (
  <Tip kind="changing" text={props.markable ? copy.settle : props.text}>{(trigger, focus) => {
    props.onFocusHandlers(focus);

    return <span {...trigger(props.markable ? { onClick: props.onMark } : undefined)} class={["row-state", { "row-mark": props.markable }]}><KindGlyph kind={props.kind} label={props.text} /></span>;
  }}</Tip>
);

const ContinueButton = (props: { node: RailNode; onFailure: (message: string) => void }) => {
  const connected = useConnectedProject();

  const act = (event: MouseEvent) => {
    event.stopPropagation();

    return connected.rail.continueHere(props.node.id).then(failed => { if (failed !== null) props.onFailure(copy.failed(copy.continueHere, failed)); });
  };

  return <Show when={props.node.kind === "agent" && props.node.can_continue_here}><span class="action-slot" data-door><BusyButton kind="icon" class="rail-continue" busyLabel={copy.continuing} aria-label={copy.continueHereAgent(props.node.name)} onClick={act}><Icon name="laptop" /></BusyButton></span></Show>;
};

const createRemovalToast = (id: () => string, onRetry: () => void) => {
  const connected = useConnectedProject();

  createMessageToast({ started: true, get message() { return connected.removalFailures.of(id()); }, get details() { return connected.removalFailures.causeOf(id()); }, dismiss: () => connected.removalFailures.clear(id()), recover: { run: () => { connected.removalFailures.clear(id()); onRetry(); }, label: copy.retry } });
};

const InboxFullBadge = (props: { id: string }) => {
  const connected = useConnectedProject();
  createEffect(() => props.id, id => { connected.notes.load(id); });

  return <Show when={connected.notes.full(props.id)}><span class="action-slot" data-slot="inbox"><Tip kind="changing" text={copy.inboxFull}>{trigger => <span {...trigger()} class="rail-message-mark" data-inbox-full="true" role="img" aria-label={copy.inboxFull}><Icon name="messages" /></span>}</Tip></span></Show>;
};

export const RailRowView = (props: {
  actions: RowActions; clearAction?: JSX.Element; clearing?: boolean; doorAction?: JSX.Element; onRetryRemoval: () => void;
  topology: RailTopology; todos: { done: number; total: number }; marks: boolean; selected: boolean;
  row: NodeRow; rootDivider?: boolean; multiple: boolean; tabbable: boolean; branch: boolean;
  note?: string | undefined;
  editing: boolean; onEditing: (editing: boolean) => void; onToggle: () => void; onOpen: (id?: string) => void;
  onRename: (name: string) => Promise<void>; onFailure: (message: string) => void;
  lifted: boolean; folded: boolean; sortRef: (element: HTMLElement | undefined) => void;
  onOpenMenu: (x: number, y: number) => void; onSettle: () => void;
}) => {
  const connected = useConnectedProject(); createRemovalToast(() => props.row.node.id, () => props.onRetryRemoval());
  let element: HTMLDivElement | undefined;

  const closeName = (restore = true) => { props.onEditing(false);

 if (restore) queueMicrotask(() => element?.focus()); };

  const workstream = () => isWorkstream(props.row.node);
  const cutName = createCutTitle(() => props.row.node.name);
  const isGroup = () => props.row.node.kind === "group";
  const folds = () => workstream() || isMode(props.row.node) && props.branch;
  const todoGroup = () => isTodoGroup(props.row.node);
  const fitted = createFitName(() => props.row.node.kind === "group" ? props.row.node.short_names : []);
  const shownName = () => todoGroup() ? fitted.text() : stepOf(props.topology, props.row.node) ?? props.row.node.name;
  const isContainer = () => workstream() || isGroup();

  const kind = createMemo((): Kind | null => rowKind(props.topology, props.row.node, node => connected.rail.dismissed(node), props.row.collapsed !== null));

  const unreachable = () => [props.row.node, ...(props.row.collapsed ? descendantsOf(props.topology, props.row.node.id) : [])].filter(isDoor).find(node => node.unreachable);
  const [unsentShown, setUnsentShown] = createSignal(false);
  const unsentTo = createMemo((last: ReturnType<typeof unreachable>) => unreachable() ?? (unsentShown() ? last : undefined));

  const waiting = () => props.row.node.kind === "workstream" ? props.row.node.waiting : undefined;
  const door = () => isDoor(props.row.node) ? props.row.node : undefined;
  const doorStatus = () => door()?.status;
  const asleep = () => asleepPhase(connected.rail, props.row.node);
  const worktree = () => door()?.worktree;

  const finished = createMemo(() => {
    if (!workstream()) return !!worktree() && connected.worktrees.finished(props.row.node.id);

    const agents = descendantsOf(props.topology, props.row.node.id).filter(node => isDoor(node) && !isWorkstream(node));

    return agents.length > 0 && agents.every(node => connected.worktrees.finished(node.id));
  });

  const resumeWait = () => door()?.resume;

  const statusLabel = () => rowStatusLabel(connected.rail, props.row.node, asleep());

  const offRow = (): string[] => {
    const load = connected.loads.of(props.row.node.id);

    return [queuedBadge() ?? "", ...waits.tipsBeside(doorStatus()?.label ?? ""), waits.work() ? copy.runs(waits.work()) : "", load ? copy.loadTip(load) : ""];
  };

  const reasons = (): string[] => {
    const count = workstream() && asleep() === null && !connected.rail.launching(props.row.node.id) ? waiting() : undefined;
    const reached = unreachable();
    const resume = !workstream() ? resumeWait() : undefined;
    const failure = workstream() ? connected.rail.doorFailure(props.row.node.id) : undefined;

    return [
      count ? copy.doorStoppedWaiting(count) : "",
      reached ? copy.cantReach(reached.name, reached.unreachable!) : "",
      copy.orderNotDelivered(door()?.undelivered),
      resume?.at ? copy.resumesAt(doorStatus()?.label ?? "", resume.at) : "",
      ...offRow(),
      failure || ""].filter(Boolean);
  };

  const alerts = () => {
    const own = level();

    return own === "quiet" || own === "all" ? copy.alertsAt(copy.alertLevels[own]) : "";
  };

  const glyphText = () => {
    const shown = kind() ?? "idle";
    const status = doorStatus();
    const cause = errorCause(status, connected.rail.dismissed(props.row.node));

    return [LABELS[shown], cause ?? (statusLabel().toLowerCase() !== LABELS[shown].toLowerCase() ? statusLabel() : ""), alerts(), ...reasons()].filter(Boolean).join(copy.comma);
  };

  const resumeAct = (event: MouseEvent) => {
    event.stopPropagation();

    return connected.rail.resumeTurn(props.row.node.id).then(failed => { if (failed !== null) props.onFailure(copy.failed(copy.resume, failed)); });
  };

  let glyphFocus: Pick<TriggerProps, "onFocusIn" | "onFocusOut"> | undefined;

  const glyphFocusOn = (event: FocusEvent, handler: JSX.EventHandlerUnion<HTMLElement, FocusEvent> | undefined) => {
    const { target, currentTarget } = event;

    if (target !== currentTarget || !(currentTarget instanceof HTMLElement) || !(target instanceof Element) || !(handler instanceof Function)) return;
    // SAFETY: the guards above narrow currentTarget to an HTMLElement and target to an Element, the event type the handler takes.
    handler(event as FocusEvent & { currentTarget: HTMLElement; target: Element });
  };

  const unread = createMemo(() => rowUnread(props.topology, props.row.node, id => connected.unseen.of(id), props.row.collapsed !== null));
  const level = createMemo(() => alertLevel(props.topology, props.row.node));
  const multiple = createMemo(() => props.multiple);
  const tabbable = createMemo(() => props.tabbable);
  const pending = createMemo<"true" | undefined>(() => connected.rail.pendingOf(props.row.node.id) ? "true" : undefined);

  const queuedBadge = () => {
    const queued = workstream() ? connected.queue.entryOf(props.row.node.id) : null;

    return queued?.start.kind === "afterTodo" ? copy.afterBadge(queued.start.todo) : null;
  };

  const reveal = createRowReveal(() => false);
  const waits = createRowWaits({ node: () => props.row.node, focusRow: () => element?.focus(), onFailure: message => props.onFailure(message) });

  const rowProps = () => ({
    class: props.rootDivider ? "rail-row row-wash rail-root-divider" : "rail-row row-wash", "data-id": props.row.node.id,
    title: !props.editing ? fullName(props.row.node) ?? cutName.title() : undefined,
    "data-multiple": multiple() ? "true" : undefined,
    "data-mode": isMode(props.row.node) ? "true" : undefined,
    "data-finished": finished() ? "true" : undefined,
    "data-editing": String(props.editing), "data-card": waits.open() ? "" : undefined, "data-clearing": props.clearing ? "" : undefined, "aria-busy": pending(), "data-kind": kind() ?? undefined, "data-lifted": String(props.lifted), "data-marks": !isContainer() && props.marks ? "kept" : "none", "data-changes": workstream() && ownedCount(connected.owned.read(props.row.node.id)) > 0 ? "" : undefined,
    style: { "--tree-depth": props.row.depth, "--indent": `calc(${props.row.depth} * var(--rail-step) + var(--rail-inset))` },
    onDblClick: (event: MouseEvent) => {
      if (!(event.target instanceof Element) || event.target.closest("button, input") || props.lifted) return;
      props.onEditing(true);
    },
    "data-reveal": reveal["data-reveal"], "data-note": props.note ? "" : undefined,
    onPointerEnter: reveal.onPointerEnter,
    onPointerLeave: reveal.onPointerLeave,
    onFocusIn: (event: FocusEvent) => { if (event.target instanceof Element && event.target.matches(":focus-visible")) reveal.onFocusIn(); glyphFocusOn(event, glyphFocus?.onFocusIn); },
    onFocusOut: (event: FocusEvent) => { reveal.onFocusOut(event); glyphFocusOn(event, glyphFocus?.onFocusOut); },
    onKeyDown: (event: KeyboardEvent) => {
      if (event.target !== event.currentTarget || event.key !== "F2" || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey || event.repeat) return;
      event.preventDefault(); event.stopPropagation(); props.onEditing(true);
    },
    onContextMenu: (press: MouseEvent) => openOnRelease(press, (x, y) => props.onOpenMenu(x, y)),
  });

  const name = () => <Show when={props.editing} fallback={<span id={`rail-name-${props.row.node.id}`} class="name" ref={el => { cutName.ref(el); fitted.faceRef(el); }}>{shownName()}</span>}>
    <NameField node={props.row.node} onCommit={props.onRename} onFailure={props.onFailure} onCancel={closeName} />
  </Show>;

  const markable = () => !folds() && !isGroup() && doorStatus()?.kind === "needs-you" && !connected.rail.dismissed(props.row.node);
  const markDone = (event: MouseEvent) => { event.stopPropagation(); props.onSettle(); };

  const choose = (event: MouseEvent) => {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || props.lifted) return;

    if (!(event.target instanceof Element) || event.target.closest("button, input, a, [contenteditable]")) return;
    element?.focus({ preventScroll: true });
    props.onOpen();
  };

  const label = () => [fullName(props.row.node) ?? props.row.node.name, ...(isMode(props.row.node) ? [copy.modeWord] : []), ...(!workstream() && doorStatus() ? [statusLabel()] : [])].join(copy.comma);

  return <TreeItem value={props.row.node.id} aria-label={label()} {...rowProps()} onClick={choose} ref={el => { element = el; props.sortRef(el); }} render={tabStop(tabbable)}>
    <Trunks depth={props.row.depth} trail={props.row.trail} stem={props.row.children} />
    <p class="line">
      <Show when={folds()}><FoldControl class="rail-chevron row-control" collapsed={!!props.row.collapsed} hidden={props.row.collapsed?.agents.length} state={glyphText()} onToggle={props.onToggle} /></Show>
      <StateDot kind={kind() ?? "idle"} text={glyphText()} markable={markable()} onMark={markDone} onFocusHandlers={focus => { glyphFocus = focus; }} />
      <span class="name-group" ref={el => { if (todoGroup()) fitted.ref(el); }}>{name()}</span>
      <span class="row-tail">
        <Show when={!isGroup()}><waits.Chip /><MachineIcon node={props.row.node} /></Show>
        <PhoneMark id={props.row.node.id} agent={props.row.node.kind === "agent"} />
        <Show when={!workstream() && resumeWait() && !resumeWait()?.at && doorStatus()?.kind === "error"}><span class="action-slot" data-slot="resume"><BusyButton kind="icon" class="rail-resume" busyLabel={copy.resuming} aria-label={copy.resumeAgent(props.row.node.name)} onClick={resumeAct}><Icon name="play" /></BusyButton></span></Show>
        <ContinueButton node={props.row.node} onFailure={props.onFailure} />
        <Show when={door()}>{d => <InboxFullBadge id={d().id} />}</Show>
        <Show when={unsentTo()}>{reached => <span class="action-slot" data-slot="unsent"><UnsentNotes reached={reached()} onOpen={props.onOpen} onShown={setUnsentShown} /></span>}</Show>
        <Show when={props.folded}><span class="action-slot" data-slot="count"><LiftedCount topology={props.topology} id={props.row.node.id} /></span></Show><UnreadDot unread={unread()} back={connected.unseen.back(props.row.node.id)} />
        <Show when={!isGroup()}>
          <ReportMark node={props.row.node} /><HeavyMark id={props.row.node.id} /><Show when={!isContainer()}><span class="action-slot" data-slot="todos"><PadsControl todos={props.todos} agent={props.row.node.id} /></span></Show><Show when={workstream()}><span class="action-slot" data-slot="needs"><PadNeedMark workstream={props.row.node.id} /></span></Show>
          <span class="action-slot" data-slot="changes"><ChangesIcon id={props.row.node.id} /></span>
          <Show when={props.row.node.kind === "agent" && !isMode(props.row.node)}><span class="action-slot" data-slot="pr"><PrMark node={props.row.node} /></span></Show>
        </Show>
        <Show when={isGroup() && todoGroup() && props.row.collapsed !== null}><span class="action-slot" data-slot="count"><AgentCount topology={props.topology} id={props.row.node.id} /></span></Show>
        <Show when={isGroup()}><FoldControl class="rail-group-chevron" collapsed={!!props.row.collapsed} onToggle={props.onToggle} /></Show>
      </span>
      <span class="row-end"><RowAge asleep={asleep()} since={doorStatus()?.since} until={props.row.node.later ? props.row.node.later_until : null} /><RowIcons actions={props.actions} clearAction={props.clearAction}>{props.doorAction}</RowIcons><span class="row-note" role="status">{props.note}</span></span>
    </p>
    <RenameMark object={props.row.node.id} />
  </TreeItem>;
};
