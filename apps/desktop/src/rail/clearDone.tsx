import { BusyButton } from "../ui/BusyButton";
import { For, Show, createSignal } from "solid-js";
import type { ClearFinished } from "@contracts/workstream/ClearFinished";
import type { ClearRefusal } from "@contracts/workstream/ClearRefusal";
import type { ClearItem } from "@contracts/workstream/ClearItem";
import type { TodoRow } from "@contracts/todo/TodoRow";
import type { Wait } from "@contracts/agent/Wait";
import type { RailNode } from "@contracts/agent/RailNode";
import type { AppSeam } from "../app/seam";
import { plainFailure } from "../app/refusalCopy";
import type { RailState } from "../state/rail";
import type { ConnectedProject } from "../state/connectedProject";
import { descendantsOf } from "../state/railTopology";
import { isDoor } from "../state/doorNode";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { Popover } from "../ui/Popover";
import { copy } from "./copy";
import { ROW, ownKeys } from "./rows";

const SLOW_MS = 150;

export const stayLines = (refused: ClearFinished["refused"]): string[] => {
  const counts = new Map<ClearRefusal | "other", number>();

  for (const { reason } of refused) {
    if (reason === "not_finished") continue;
    const key = reason && copy.clearStayReasons[reason] ? reason : "other";
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }

  return [...counts].map(([reason, count]) => {
    const words = reason === "other" ? copy.clearStayOther : copy.clearStayReasons[reason] ?? copy.clearStayOther;

    return copy.clearStayLine(count, words[count === 1 ? 0 : 1]);
  });
};

const HOLDS: ReadonlySet<Wait["kind"]> = new Set(["wake", "ask"]);

type Known = { seen: (id: string) => boolean; todos: readonly TodoRow[] };

export const finished = (nodes: readonly RailNode[], workstream: string, known: Known): string[] =>
  descendantsOf(nodes, workstream).flatMap(node =>
    node.kind === "agent" && isDoor(node) && (node.status?.kind === "idle" || node.status?.kind === "done") && BigInt(node.status.finished) > 0n && known.seen(node.id) ? [node.id] : []);

export const clearable = (nodes: readonly RailNode[], workstream: string, known: Known): string[] => {
  const staying = new Set(known.todos.flatMap(todo => !todo.done && todo.owner?.kind === "agent" ? [todo.owner.id] : []));

  for (const node of nodes) if (isDoor(node) && node.waits.some(wait => HOLDS.has(wait.kind))) staying.add(node.id);

  return finished(nodes, workstream, known).filter(id => !staying.has(id));
};

type Preview = { kind: "read"; result: ClearFinished } | { kind: "failed"; cause: string };

type Context = {
  app: AppSeam;
  connected: ConnectedProject;
  rail: Pick<RailState, "nodes" | "hide" | "keepRemoved" | "refresh" | "selected">;
  todos: () => readonly TodoRow[];
  select: (id: string) => void;
  focusRow: (id: string) => void;
  onFailure: (message: string, row: string) => void;
};

export const createClearDone = (context: Context) => {
  const [open, setOpen] = createSignal<string | null>(null);
  const [preview, setPreview] = createSignal<Preview | null>(null);
  const [slow, setSlow] = createSignal<string | null>(null);
  let reading: { id: string } | null = null;

  const known = (): Known => ({ seen: id => !context.connected.unseen.of(id), todos: context.todos() });

  const offered = (id: string) => clearable(context.rail.nodes, id, known()).length > 0;

  const begin = async (id: string) => {
    if (reading?.id === id) return;

    const turn = reading = { id };
    const late = setTimeout(() => { if (turn === reading) setSlow(id); }, SLOW_MS);
    const agents = finished(context.rail.nodes, id, known());

    const read = async (): Promise<Preview> => {
      try {
        return { kind: "read", result: await context.app.rpc("workstream.clear_finished", { id, agents, todos: [], preview: true }) };
      } catch (error) {
        return { kind: "failed", cause: plainFailure(error instanceof Error ? error : new Error(String(error))) };
      }
    };

    const answer = await read();

    clearTimeout(late);

    if (turn !== reading) return;
    reading = null;
    setSlow(null);
    setPreview(answer);
    setOpen(id);
  };

  const close = () => { reading = null; setSlow(null); setOpen(null); };

  const show = (id: string) => { close(); context.select(id); };

  const run = async (id: string, result: ClearFinished) => {
    const ids = result.cleared.map(item => item.id);
    const lift = context.rail.hide(ids);
    const wasSelected = ids.includes(context.rail.selected() ?? "");
    close();

    if (wasSelected) context.select(id);
    context.focusRow(id);

    try {
      const done = await context.app.rpc("workstream.clear_finished", { id, agents: ids, todos: [] });
      const gone = new Set(done.cleared.map(item => item.id));
      context.rail.keepRemoved([...gone]);
      await context.rail.refresh();
      lift();

      if (gone.size === 0) return;
      const project = (await context.app.rpc("daemon.ping", null)).projectKey;
      const taken = await context.app.rpc("rail.deletion", { project, operation: done.operation }).catch(() => null);
      const receipt = taken?.deletion ?? { project, operation: done.operation, id, restored: false };

      context.connected.drafts.undo.recordCleared(receipt, result.cleared.filter(item => gone.has(item.id)).map(item => item.name), stayLines(done.refused).join(", "), "rail");
    } catch (error) {
      lift();
      await context.rail.refresh();
      context.onFailure(copy.clearFailed(plainFailure(error instanceof Error ? error : new Error(String(error)))), id);
      context.focusRow(id);
    }
  };

  const confirm = (id: string, result: ClearFinished): void => { void run(id, result); };

  return { open, offered, request: begin, close, show, preview, slow, confirm, focusRow: context.focusRow };
};

export type ClearDone = ReturnType<typeof createClearDone>;

const Names = (props: { items: readonly ClearItem[]; stay?: true; show: (id: string) => void }) =>
  <ul class={["rail-clear-list", { "rail-clear-stay": props.stay === true }]}><For each={props.items}>{item => <li>
    <button type="button" class="rail-clear-name" onClick={() => props.show(item.id)}>{item.name}</button>
    <Show when={item.reason}>{reason => <p class="rail-clear-note">{copy.clearNotes[reason()] ?? copy.clearNoteOther}</p>}</Show>
  </li>}</For></ul>;

const Card = (props: { id: string; clear: ClearDone; primary: (element: HTMLElement) => void }) => {
  const dismiss = Popover.dismiss();

  const read = () => {
    const state = props.clear.preview();

    return state?.kind === "read" ? state.result : null;
  };

  const failed = () => {
    const state = props.clear.preview();

    return state?.kind === "failed" ? state.cause : null;
  };

  const go = () => read()?.cleared ?? [];
  const stay = () => read()?.refused.filter(item => item.reason !== "not_finished") ?? [];
  const show = (id: string) => { dismiss?.(); props.clear.show(id); };

  const leave = () => { props.clear.close(); setTimeout(() => props.clear.focusRow(props.id), 0); };

  return <>
    <h2>{failed() !== null ? copy.clearUnread : go().length > 0 ? copy.clearTitle(go().length) : copy.clearNone}</h2>
    <Show when={failed()}>{cause => <p role="status">{cause()}</p>}</Show>
    <Show when={go().length + stay().length > 0}>
      <div class="rail-clear-lists" data-popover-scroll>
        <Show when={go().length > 0}><Names items={go()} show={show} /></Show>
        <Show when={stay().length > 0}>
          <Show when={go().length > 0}><h3>{copy.clearStay}</h3></Show>
          <Names items={stay()} {...(go().length > 0 ? { stay: true as const } : {})} show={show} />
        </Show>
      </div>
    </Show>
    <Show when={go().some(item => item.reason)}><p class="rail-clear-note">{copy.clearUndo}</p></Show>
    <div class="rail-clear-actions" onKeyDown={press => { if (press.key === "Enter" || press.key === " ") press.stopPropagation(); }}>
      <Show when={failed() !== null || go().length > 0} fallback={<button type="button" data-button="quiet" ref={props.primary} onClick={leave}>{copy.close}</button>}>
        <button type="button" data-button="quiet" onClick={leave}>{failed() === null ? copy.keep : copy.close}</button>
        <BusyButton kind="primary" busyLabel={copy.retrying} ref={props.primary} onClick={() => {
          const result = read();

          if (!result) return props.clear.request(props.id);
          dismiss?.();
          props.clear.confirm(props.id, result);

          return undefined;
        }}>{failed() === null ? copy.clearConfirm(go().length) : copy.retry}</BusyButton>
      </Show>
    </div>
  </>;
};

export const ClearDoneIcon = (props: { node: RailNode; clear: ClearDone }) => {
  let primary: HTMLElement | undefined;
  let icon: HTMLElement | undefined;
  const slow = () => props.clear.slow() === props.node.id;

  return (
    <Popover.Root open={props.clear.open() === props.node.id} finalFocusEl={() => icon?.closest<HTMLElement>(ROW)} initialFocusEl={() => primary} onOpenChange={({ open }) => { if (open) void props.clear.request(props.node.id); else props.clear.close(); }}>
    <Popover.Trigger render={attributes => <IconButton {...attributes} {...ownKeys} ref={[attributes.ref, (element: HTMLElement) => { icon = element; }]} aria-label={copy.clearDone} aria-busy={slow() ? "true" : undefined} onClick={(event: MouseEvent) => { event.stopPropagation(); attributes.onClick?.(event); }}><Show when={slow()} fallback={<Icon name="clear" />}><span class="busy-mark rail-clear-reading" /></Show></IconButton>} />
    <Popover.Content aria-label={copy.clearDone} class="rail-clear-done" stack onClick={click => click.stopPropagation()} side="bottom" align="start" sideOffset={4}>
      <Card id={props.node.id} clear={props.clear} primary={element => { primary = element; }} />
    </Popover.Content>
  </Popover.Root>  );
};
