import { For, Show, createSignal } from "solid-js";
import type { ClearFinished } from "@contracts/workstream/ClearFinished";
import type { ClearRefusal } from "@contracts/workstream/ClearRefusal";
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
import { ownKeys } from "./rows";

const reasons: Partial<Record<ClearRefusal, [string, string]>> = {
  asking: ["asking you", "asking you"],
  open_todo: ["has an open Todo", "have an open Todo"],
  blocker_of_open_todo: ["blocks an open Todo", "block an open Todo"],
  waiting: ["is waiting", "are waiting"],
  unlanded: ["has unlanded work", "have unlanded work"],
  unreported: ["has not reported", "have not reported"],
  dirty_worktree: ["has unsaved files", "have unsaved files"],
  worktree_unchecked: ["is not checked", "are not checked"],
};

const other: [string, string] = ["is kept", "are kept"];

export const stayLines = (refused: ClearFinished["refused"]): string[] => {
  const counts = new Map<ClearRefusal | "other", number>();

  for (const { reason } of refused) {
    if (reason === "not_finished") continue;
    const key = reason && reasons[reason] ? reason : "other";
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }

  return [...counts].map(([reason, count]) => {
    const words = reason === "other" ? other : reasons[reason] ?? other;

    return copy.clearStayLine(count, words[count === 1 ? 0 : 1]);
  });
};

export const clearable = (nodes: readonly RailNode[], seen: (id: string) => boolean, workstream: string): string[] =>
  descendantsOf(nodes, workstream).flatMap(node =>
    node.kind === "agent" && isDoor(node) && (node.status?.kind === "idle" || node.status?.kind === "done") && BigInt(node.status.finished) > 0n && seen(node.id) ? [node.id] : []);

type Preview = { kind: "reading" } | { kind: "read"; result: ClearFinished } | { kind: "failed"; cause: string };

type Context = {
  app: AppSeam;
  connected: ConnectedProject;
  rail: Pick<RailState, "nodes" | "hide" | "keepRemoved" | "refresh" | "selected">;
  select: (id: string) => void;
  focusRow: (id: string) => void;
  onFailure: (message: string, row: string) => void;
};

export const createClearDone = (context: Context) => {
  const [open, setOpen] = createSignal<string | null>(null);
  const [preview, setPreview] = createSignal<Preview>({ kind: "reading" });
  const [candidates, setCandidates] = createSignal<string[]>([]);
  const icons = new Map<string, HTMLElement>();
  let reading = 0;

  const candidatesOf = (id: string) => clearable(context.rail.nodes, seen => !context.connected.unseen.of(seen), id);

  const offered = (id: string) => candidatesOf(id).length > 0;

  const failure = (error: Error) => plainFailure(error);

  const begin = async (id: string) => {
    const agents = candidatesOf(id);
    const turn = ++reading;
    setCandidates(agents);
    setPreview({ kind: "reading" });
    setOpen(id);

    try {
      const result = await context.app.rpc("workstream.clear_finished", { id, agents, todos: [], preview: true });

      if (turn === reading) setPreview({ kind: "read", result });
    } catch (error) {
      if (turn === reading) setPreview({ kind: "failed", cause: failure(error instanceof Error ? error : new Error(String(error))) });
    }
  };

  const close = () => { reading += 1; setOpen(null); };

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
      context.onFailure(copy.clearFailed(failure(error instanceof Error ? error : new Error(String(error)))), id);
      icons.get(id)?.focus();
    }
  };

  const confirm = (id: string, result: ClearFinished): void => { void run(id, result); };

  return { open, offered, request: begin, close, preview, candidates, confirm, icons };
};

export type ClearDone = ReturnType<typeof createClearDone>;

const Card = (props: { id: string; clear: ClearDone; primary: (element: HTMLElement) => void }) => {
  const dismiss = Popover.dismiss();

  const read = () => {
    const state = props.clear.preview();

    return state.kind === "read" ? state.result : null;
  };

  const count = () => read()?.cleared.length ?? props.clear.candidates().length;

  const failed = () => {
    const state = props.clear.preview();

    return state.kind === "failed" ? state.cause : null;
  };

  const stay = () => stayLines(read()?.refused ?? []);
  const ready = () => (read()?.cleared.length ?? 0) > 0;

  return <>
    <h2>{copy.clearTitle(count())}</h2>
    <div class="rail-clear-lists" style={{ "--lines": Math.max(props.clear.candidates().length, 1) }}>
      <div>
        <p class="rail-clear-heading">{copy.clearGo}</p>
        <ul class="rail-clear-list"><For each={read()?.cleared ?? []}>{item => <li>{item.name}</li>}</For></ul>
      </div>
      <Show when={stay().length > 0}>
        <div class="rail-clear-stay">
          <p class="rail-clear-heading">{copy.clearStay}</p>
          <ul class="rail-clear-list"><For each={stay()}>{line => <li>{line}</li>}</For></ul>
        </div>
      </Show>
    </div>
    <Show when={failed()}>{cause => <p class="rail-clear-heading" role="status">{copy.clearPreviewFailed(cause())}</p>}</Show>
    <div class="rail-clear-actions" onKeyDown={press => { if (press.key === "Enter" || press.key === " ") press.stopPropagation(); }}>
      <button type="button" data-button="quiet" onClick={() => { props.clear.close(); setTimeout(() => props.clear.icons.get(props.id)?.focus(), 0); }}>{copy.keep}</button>
      <button type="button" data-button="primary" ref={props.primary} aria-disabled={ready() ? undefined : "true"} onClick={() => { const result = read();

 if (result && ready()) { dismiss?.(); props.clear.confirm(props.id, result); } }}>{copy.clearConfirm(count())}</button>
    </div>
  </>;
};

export const ClearDoneIcon = (props: { node: RailNode; clear: ClearDone }) => {
  let primary: HTMLElement | undefined;

  return (
    <Popover.Root open={props.clear.open() === props.node.id} finalFocusEl={() => props.clear.icons.get(props.node.id)} initialFocusEl={() => primary} onOpenChange={({ open }) => { if (open) props.clear.request(props.node.id); else props.clear.close(); }}>
    <Popover.Trigger render={attributes => <IconButton {...attributes} {...ownKeys} aria-label={copy.clearDone} ref={[attributes.ref, (element: HTMLElement) => { props.clear.icons.set(props.node.id, element); }]}><Icon name="clear" /></IconButton>} />
    <Popover.Content aria-label={copy.clearDone} class="rail-clear-done" side="bottom" align="start" sideOffset={4}>
      <Card id={props.node.id} clear={props.clear} primary={element => { primary = element; }} />
    </Popover.Content>
  </Popover.Root>  );
};
