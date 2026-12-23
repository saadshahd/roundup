import { plainFailure } from "../app/refusalCopy";
import { CopyButton } from "../ui/CopyButton";
import { Icon } from "../ink/Icon";
import { createMessageToast } from "../ink/messageToast";
import { copy } from "./copy";
import { createEffect, createMemo, createSignal, For, onCleanup, Show, untrack } from "solid-js";
import type { Event } from "@contracts/Event";
import type { Change } from "@contracts/todo/Change";

import { useConnectedProject } from "../state/connectedProject";
import { createReply } from "../state/read";
import { doesClearTodoFailure } from "../app/failureOf";
import { createSavedFailure } from "./EditableText";

const ids = (list: number[]) => [...list].sort((a, b) => a - b).map((id) => `#${id}`).join(", ");

const contentLines = ({ before, after }: Change): string[] => {
  const text: string[] = [];

  if (!before) text.push(copy.changeCreated(after.title));
  else if (before.title !== after.title) text.push(copy.changeRenamed(after.title));

  if (before ? before.body !== after.body : after.body !== "") text.push(after.body ? copy.changeBodyWritten : copy.changeBodyCleared);

  if (before && before.done !== after.done) text.push(after.done ? copy.changeDone : copy.changeReopened);

  return text;
};

const blockerLines = ({ before, after }: Change): string[] => {
  const added = after.blockers.filter((id) => !before?.blockers.includes(id));
  const removed = before?.blockers.filter((id) => !after.blockers.includes(id)) ?? [];
  const text: string[] = [];

  if (added.length) text.push(copy.changeWaitsOn(ids(added)));

  if (removed.length) text.push(copy.changeStoppedWaitingOn(ids(removed)));

  return text;
};

const ownerLines = ({ before, after }: Change, agentName: (id: string) => string): string[] => {
  const ownerId = (owner: Change["after"]["owner"]) => (owner ? `${owner.kind}:${owner.id}` : null);

  if (ownerId(before?.owner ?? null) === ownerId(after.owner) || (!before && !after.owner)) return [];

  return [after.owner ? copy.changeAssigned(after.owner.kind === "agent" ? agentName(after.owner.id) : copy.me) : copy.changeUnassigned];
};

const lines = (change: Change, agentName: (id: string) => string, now: number): string[] => {
  const text = [...contentLines(change), ...blockerLines(change), ...ownerLines(change, agentName)];

  if (change.handed) text.push(copy.changeHandedTo(agentName(change.handed.id)));

  const actor = change.actor && change.actor.kind !== "user" && !change.handed ? agentName(change.actor.id) : null;

  const named = actor ? text.map((line) => copy.changeByActor(line, actor)) : text;

  return change.changed_at === null ? named : named.map((line) => copy.changeAt(line, copy.commentTime(change.changed_at!, now)));
};

const changesHistory = (event: Event, id: number) =>
  (event.name === "todo.updated" || event.name === "todo.unblocked") && event.data.id === id
  || (event.name === "todo.restored" || event.name === "todo.deleted") && event.data.id !== id;

export const createTodoHistory = (props: { id: number; saved?: (() => number) | undefined; onCapture?: ((change: Change | undefined) => void) | undefined; exposed: () => boolean }) => {
  const { app, events, drawer, rail, now } = useConnectedProject();
  const content = untrack(drawer.content);
  const [copyFailure, failCopy] = createSavedFailure(() => props.saved?.() ?? 0);
  const history = createReply(() => props.id, id => app.rpc("todo.getHistory", { id }));
  const loaded = () => history.error() ? undefined : history.reply();
  const firstSeq = createMemo<number | null>(previous => previous ?? loaded()?.changes.at(-1)?.seq ?? (loaded() ? 0 : null));

  const opened = createMemo<boolean>(previous => previous || props.exposed() && drawer.content() === content);

  const read = createReply(
    () => opened() && (firstSeq() ?? 0) > 0 && { id: props.id, through: firstSeq() ?? 0 },
    args => app.rpc("todo.readHistory", args),
  );

  const [dismissed, dismiss] = createSignal<unknown>(null);
  const problem = () => history.error() ?? read.error();

  const failure = () => {
    const error = problem();

    return error && error !== dismissed() ? plainFailure(error) : null;
  };

  createEffect(loaded, latest => {
    if (latest) props.onCapture?.(latest.changes.at(-1));
  });

  onCleanup(events.subscribe((event) => {
    if (doesClearTodoFailure(event, props.id)) failCopy(null);

    if (changesHistory(event, props.id)) history.refetch();
  }));

  createMessageToast({ started: true, get message() { return copyFailure() ?? failure(); }, dismiss: () => { failCopy(null); dismiss(problem()); }, recover: { run: () => { history.refetch(); read.refetch(); }, label: copy.retryHistory } });

  return {
    changes: () => loaded()?.changes,
    copy: <Show when={loaded()}>{record => <CopyButton data-button="icon" class="word" aria-label={copy.copy} app={app} text={JSON.stringify({
      lines: record().changes.flatMap(change => lines(change, id => rail.nodes.find(node => node.id === id)?.name ?? copy.missingAgent, now())),
      history: record(), failure: failure(),
    }, null, 2)} onSuccess={() => failCopy(null)} onFailure={error => failCopy(copy.copyDraftFailure(error instanceof Error ? plainFailure(error) : String(error)))}><Icon name="copy" /></CopyButton>}</Show>,
    entry: (change: Change) => <div class="todo-change" data-change={change.seq}>
      <span class="todo-activity-dot" aria-hidden="true" />
      <div><For each={lines(change, id => rail.nodes.find(node => node.id === id)?.name ?? copy.missingAgent, now())}>{line => <p>{line}</p>}</For></div>
    </div>,
  };
};
