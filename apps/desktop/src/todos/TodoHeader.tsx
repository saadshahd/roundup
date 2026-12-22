import { plainFailure } from "../app/refusalCopy";
import { applied } from "../app/pending";
import { createSignal } from "solid-js";
import { captureFocus, returnFocus } from "../keys/focus";
import type { TodoRow } from "@contracts/todo/TodoRow";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { CopyButton } from "../ui/CopyButton";
import { Menu } from "../ui/Menu";
import { AfterFirstFrame } from "../ui/AfterFirstFrame";
import { useConnectedProject } from "../state/connectedProject";
import { ownersOnRail, sameOwner } from "../shelf/scope";
import { ownersToOffer } from "./ownerAssignment";
import { createExtensionOwners } from "./extensionOwners";
import { OwnerPicker } from "./OwnerPicker";
import { HomePicker } from "./HomePicker";
import { homeNameOf, homesToOffer } from "./homes";
import { copy } from "./copy";

export const TodoHeader = (props: {
  todo: TodoRow;
  navigation: string | null;
  order: readonly number[];
  navigate: (id: number) => void;
  remove: () => void;
  deleting: boolean;
  fail: (message: string | null) => void;
  registerOwner: (open: (anchor: HTMLButtonElement) => void) => void;
}) => {
  const connected = useConnectedProject();
  const [picking, pick] = createSignal<{ id: number; anchor: HTMLElement; focus: ReturnType<typeof captureFocus> } | null>(null);
  const setPicking = (target: { id: number; anchor: HTMLElement } | null) => pick(target && { ...target, focus: captureFocus(true) });
  const [moving, move] = createSignal<{ id: number; anchor: HTMLElement; focus: ReturnType<typeof captureFocus> } | null>(null);
  const setMoving = (target: { id: number; anchor: HTMLElement } | null) => move(target && { ...target, focus: captureFocus(true) });
  const [actions, setActions] = createSignal(false);
  const [agentsOnly, setAgentsOnly] = createSignal(false);
  let trigger: HTMLButtonElement | undefined;
  const assign = (anchor: HTMLButtonElement) => { if (!props.todo.done) { setAgentsOnly(false); setPicking({ id: props.todo.id, anchor }); } };

  props.registerOwner(assign);
  const extensionOwners = createExtensionOwners(connected);
  const offers = () => ownersToOffer(connected, props.todo, agentsOnly() ? [] : extensionOwners()).filter(owner => !agentsOnly() || owner.actor?.kind === "agent");
  const at = () => props.order.indexOf(props.todo.id);

  const go = (step: number) => { const id = props.order[at() + step];

 if (at() >= 0 && id !== undefined) props.navigate(id); };

  const attempt = async (call: () => Promise<TodoRow>) => {
    try { await call(); props.fail(null); }
    catch (error) { if (!(error instanceof Error)) throw error; props.fail(plainFailure(error)); }
  };

  const closePicker = () => { const anchor = picking()?.anchor; setPicking(null); anchor?.focus(); };

  const closeHome = () => { setMoving(null); trigger?.focus(); };

  // R9119b: the first frame holds the two navigation buttons without their tooltips; the tooltips mount a frame later.

  const bareProps = (bare: boolean) => bare ? { bare: true as const } : {};

  const step = (bare: boolean) => <>
    <IconButton {...bareProps(bare)} data-todo-navigation ref={button => { if (props.navigation === copy.previousTodo) returnFocus(button); }} aria-label={copy.previousTodo} disabled={at() <= 0} onClick={() => go(-1)}><Icon name="left" /></IconButton>
    <IconButton {...bareProps(bare)} data-todo-navigation ref={button => { if (props.navigation === copy.nextTodo) returnFocus(button); }} aria-label={copy.nextTodo} disabled={at() < 0 || at() >= props.order.length - 1} onClick={() => go(1)}><Icon name="right" /></IconButton>
  </>;

  return <>
    <header class="todo-header">
      <div class="todo-breadcrumb"><span>{connected.project.name}</span><Icon name="right" /><span class="todo-breadcrumb-title">{props.todo.title}</span></div>
      <div class="todo-header-actions">
        <AfterFirstFrame fallback={<>{step(true)}</>}>{step(false)}</AfterFirstFrame>
        <CopyButton class="word mono" app={connected.app} text={`#${props.todo.id}`} aria-label={copy.copyTodoId} onFailure={error => props.fail(plainFailure(error))}>#{props.todo.id}</CopyButton>
        <AfterFirstFrame fallback={<IconButton bare icon="more" tabindex={-1} aria-hidden="true" aria-label={copy.todoMoreActions}><Icon name="more" /></IconButton>}>
        <Menu.Root open={actions()} onOpenChange={({ open }) => setActions(open)} onAction={value => {
          if (value === "delete") props.remove();

          if (value === "owner" && trigger) assign(trigger);

          if (value === "hand" && trigger && !props.todo.done) { setAgentsOnly(true); setPicking({ id: props.todo.id, anchor: trigger }); }

          if (value === "home" && trigger) setMoving({ id: props.todo.id, anchor: trigger });
        }}>
          <Menu.Trigger ref={(element: HTMLButtonElement) => { trigger = element; }} render={attributes => <IconButton {...attributes} icon="more" aria-label={copy.todoMoreActions}><Icon name="more" /></IconButton>} />
          <Menu.Content aria-label={copy.todoActions}>
            <Menu.Item value="owner" disabled={props.todo.done}>{copy.assign}</Menu.Item>
            <Menu.Item value="hand" disabled={props.todo.done || !ownersOnRail(connected).some(owner => owner.actor?.kind === "agent" && !sameOwner(owner.actor, props.todo.owner))}>{copy.handToAgent}</Menu.Item>
            <Menu.Item value="home">{copy.todoHome(homeNameOf(connected.rail.nodes, props.todo.home))}</Menu.Item>
            <Menu.Group><Menu.GroupLabel>{copy.createdBy(props.todo.creator.kind === "user" ? copy.me : connected.rail.nameOf(props.todo.creator))}</Menu.GroupLabel></Menu.Group>
            <Menu.Item value="delete" disabled={props.deleting}>{copy.deleteTodo}</Menu.Item>
          </Menu.Content>
        </Menu.Root>
        </AfterFirstFrame>
      </div>
    </header>
    <AfterFirstFrame>
    <OwnerPicker target={picking} offers={offers} label={id => copy.ownersFor(id ?? "")} close={closePicker}
      choose={(id, owner) => { closePicker();

 if (!props.todo.done) void attempt(() => applied(() => connected.app.rpc("todo.assign", { id, owner }))); }} />
    <HomePicker target={moving} offers={() => homesToOffer(connected.rail.nodes, props.todo.home)} close={closeHome}
      choose={(id, home) => { closeHome(); void attempt(() => applied(() => connected.app.rpc("todo.move", { id, home }))); }} />
    </AfterFirstFrame>
  </>;
};
