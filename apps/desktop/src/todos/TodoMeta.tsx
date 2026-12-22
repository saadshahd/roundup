import { plainFailure } from "../app/refusalCopy";
import { applied } from "../app/pending";
import { createMemo, createSignal, For, Show } from "solid-js";
import type { TodoRow } from "@contracts/todo/TodoRow";
import { copy } from "./copy";
import { useConnectedProject } from "../state/connectedProject";
import { Icon } from "../ink/Icon";
import { Menu } from "../ui/Menu";
import { AfterFirstFrame } from "../ui/AfterFirstFrame";
import { createCutTitle } from "../ui/cutTitle";
import { PriorityIcon } from "./PriorityIcon";
import { TickBox } from "./TickBox";
import { BlockerMenu } from "./BlockerMenu";
import { blockerChoices, type blockerGraph } from "./todoView";

export const TodoMeta = (props: {
  todo: TodoRow;
  graph: ReturnType<typeof blockerGraph>;
  toggle: () => Promise<string | null>;
  change: (action: "add" | "remove", blocker: number, target?: TodoRow) => void;
  owner: string;
  place?: "mac" | "ci" | undefined;
  assign: (anchor: HTMLButtonElement) => void;
  fail: (message: string | null) => void;
}) => {
  const { app } = useConnectedProject();
  const [offering, setOffering] = createSignal(false);
  const [blocking, setBlocking] = createSignal(false);
  let blockerButton: HTMLButtonElement | undefined;
  let blockingButton: HTMLButtonElement | undefined;
  const choices = createMemo(() => blockerChoices(props.todo, props.graph));
  const known = () => props.graph.known;
  const ownerCut = createCutTitle(() => props.owner);

  const priorities = copy.todoPriorities;
  const priorityLabel = () => priorities.find(priority => priority.value === props.todo.priority)?.label;
  // R9119b: the first frame holds each closed popup's trigger box; its machine mounts a frame later.
  const blockerStub = (label: string) => <button type="button" tabindex={-1} aria-hidden="true" data-button="add" class="word todo-blocker-trigger" aria-label={label}><Icon name="branch" />{label}</button>;

  return <div class="todo-meta" aria-label={copy.todoDetails}>
    <span class="todo-meta-state"><TickBox todo={props.todo} onToggle={props.toggle} /></span>
    <AfterFirstFrame fallback={<button type="button" tabindex={-1} aria-hidden="true" data-button="quiet" class="word todo-meta-chip" aria-label={copy.todoPriority}><PriorityIcon priority={props.todo.priority} />{priorityLabel()}</button>}><Menu.Root onAction={value => {
      const choice = priorities.find(priority => (priority.value ?? "unset") === value);

      if (!choice || choice.value === props.todo.priority) return;
      void applied(() => app.rpc("todo.update", { id: props.todo.id, title: null, body: null, priority: choice.value }))
        .then(() => props.fail(null), error => { if (!(error instanceof Error)) throw error; props.fail(plainFailure(error)); });
    }}>
      <Menu.Trigger data-button="quiet" class="word todo-meta-chip" aria-label={copy.todoPriority}><PriorityIcon priority={props.todo.priority} />{priorityLabel()}</Menu.Trigger>
      <Menu.Content aria-label={copy.todoPriority}><For each={priorities}>{priority => <Menu.Item value={priority.value ?? "unset"}><PriorityIcon priority={priority.value} />{priority.label}</Menu.Item>}</For></Menu.Content>
    </Menu.Root></AfterFirstFrame>
    <AfterFirstFrame fallback={blockerStub(copy.blockedByCount(choices().blockers.filter(todo => !todo.done).length))}><BlockerMenu open={offering()} onOpenChange={setOffering}
      label={copy.blockedByCount(choices().blockers.filter(todo => !todo.done).length)} icon={<Icon name="branch" />}
      related={choices().blockers} others={choices().offeredBlockers}
      buttonRef={element => { blockerButton = element; }}
      onPick={id => { blockerButton?.focus(); props.change("add", id); }}
      onRemove={id => { blockerButton?.focus(); props.change("remove", id); }} /></AfterFirstFrame>
    <AfterFirstFrame fallback={blockerStub(copy.blockingCount(choices().blocking.filter(todo => !todo.done).length))}><BlockerMenu open={blocking()} onOpenChange={setBlocking}
      label={copy.blockingCount(choices().blocking.filter(todo => !todo.done).length)} icon={<Icon name="branch" />}
      related={choices().blocking} others={choices().offeredBlocking}
      buttonRef={element => { blockingButton = element; }}
      onPick={id => { blockingButton?.focus(); const target = known().get(id);

 if (target) props.change("add", props.todo.id, target); }}
      onRemove={id => { blockingButton?.focus(); const target = known().get(id);

 if (target) props.change("remove", props.todo.id, target); }} /></AfterFirstFrame>
    <button data-button="quiet" type="button" class="word todo-meta-chip" disabled={props.todo.done} onClick={event => props.assign(event.currentTarget)}><Icon name="bot" /><span class="todo-meta-name" {...ownerCut.attrs()}>{props.owner}</span></button>
    <Show when={props.place}>{place => <span class="word todo-meta-place" aria-label={copy.askerPlaceLabel}>{copy.askerPlace[place()]}</span>}</Show>
  </div>;
};
