import { Combobox } from "../ui/Combobox";
import { LEADER } from "../keys/chords";
import { registerKeys } from "../keys/registry";
import { rowButtonOf } from "./triage";
import type { TodosState } from "./state";
import type { ConnectedProject } from "../state/connectedProject";
import { ownersOnRail, sameOwner } from "../shelf/scope";
import { captureFocus } from "../keys/focus";
import { createSignal, flush, For, Show, untrack, type Accessor } from "solid-js";
import type { Actor } from "@contracts/Actor";
import { Menu } from "../ui/Menu";
import { copy } from "./copy";
import { pickerAnchor } from "./pickerAnchor";
import type { Owner } from "../shelf/scope";

const NEW_WORKSTREAM = "new-workstream";

export const OwnerPicker = <Id extends number | string>(props: {
  target: Accessor<{ id: Id; anchor: HTMLElement; focus?: ReturnType<typeof captureFocus> } | null>;
  offers: Accessor<readonly Owner[]>;
  label: (id: Id | undefined) => string;
  replacement?: () => HTMLElement | null | undefined;
  choose: (id: Id, owner: Actor | null) => void;
  newWorkstream?: (id: Id) => void;
  close: () => void;
}) => {
  // U3743: `New Workstream…` hands over only once the picker has exited, so its close cannot return focus over the dialog.
  // U3743b: the hand-over belongs to the target it was chosen for; a gone or newer target ends it, so an exit that never completes cannot keep the picker shut.
  const [leaving, setLeaving] = createSignal<ReturnType<typeof props.target>>(null);
  const handingOver = () => leaving() !== null && leaving() === props.target();
  const anchor = pickerAnchor(props);

  return (
  <Menu.Root initialFocus={props.target()?.focus}
    open={props.target() !== null && !handingOver() && (props.offers().length > 0 || !!props.newWorkstream)}
    onOpenChangeComplete={open => {
      if (open) return;
      const chosen = leaving();

      if (chosen === null) return;
      setLeaving(null);

      if (chosen === untrack(props.target)) props.newWorkstream?.(chosen.id);
    }}
    onOpenChange={({ open }) => { if (!open && !untrack(handingOver)) props.close(); }}
    onAction={value => {
      const target = props.target();
      const offer = props.offers().find(each => each.id === value);

      // The press closes the menu as this returns, and that close reads who is handing over: the write must be visible by then.
      if (target && value === NEW_WORKSTREAM) { setLeaving(target); flush(); }
      else if (target && offer) props.choose(target.id, offer.actor);
    }}
  >
    <Menu.Content side="bottom" align="start" anchor={anchor} class="owner-picker" aria-label={props.label(props.target()?.id)}>
      <For each={props.offers()}>{offer => <>
        <Show when={props.newWorkstream && offer.id === "unassigned"}><Menu.Item value={NEW_WORKSTREAM}>{copy.newWorkstreamOffer}</Menu.Item></Show>
        <Menu.Item value={offer.id}>{offer.name}</Menu.Item>
      </>}</For>
      <Show when={props.newWorkstream && !props.offers().some(offer => offer.id === "unassigned")}><Menu.Item value={NEW_WORKSTREAM}>{copy.newWorkstreamOffer}</Menu.Item></Show>
    </Menu.Content>
  </Menu.Root>
  );
};

export const OwnerCommand = (props: {
  active: Accessor<boolean>;
  selected: () => number | undefined;
  todos: TodosState;
  connected: ConnectedProject;
  assign: (id: number, owner: Actor | null) => Promise<void>;
}) => {
  const [assigning, setAssigning] = createSignal<number | null>(null);
  const [ownerQuery, setOwnerQuery] = createSignal("");
  let ownerPanel: HTMLElement | undefined;
  let ownerFocus = captureFocus();

  const eligible = (id: number | undefined | null) => {
    const current = id == null ? undefined : props.todos.byId().get(id);

    return ownersOnRail(props.connected).filter(owner => owner.actor?.kind === "agent" && current && !sameOwner(owner.actor, current.owner));
  };

  const ownerMatches = () => eligible(assigning()).filter(owner => owner.name.toLowerCase().includes(ownerQuery().toLowerCase()));
  const [ownerPicked, setOwnerPicked] = createSignal<string | null>(null);
  const ownerHighlight = () => ownerMatches().some(owner => owner.id === ownerPicked()) ? ownerPicked() : ownerMatches()[0]?.id ?? null;
  const assignable = (id: number | undefined) => props.active() && id !== undefined && props.todos.byId().get(id)?.done === false && eligible(id).length > 0;

  registerKeys({ kind: "leader" }, [{ action: LEADER["leader.assign"], when: () => assignable(props.selected()), capture: () => {
    const id = props.selected();

    return { available: () => assignable(id),
      invoke: () => { if (id !== undefined) { ownerFocus = captureFocus(true); setOwnerQuery(""); setAssigning(id); } } };
  } }]);
  registerKeys({ kind: "layer", element: () => ownerPanel, active: () => assigning() !== null, modal: true }, [
    { chords: ["Escape"], run: () => { const id = assigning(); setAssigning(null);

 if (id !== null) rowButtonOf(id)?.focus(); } },
  ]);

  return <>      <Show when={assigning() !== null}><section class="switcher" ref={ownerPanel}>
        <Combobox.Root items={ownerMatches().map(owner => ({ value: owner.id, label: owner.name }))} inputValue={ownerQuery()} onInput={setOwnerQuery} highlightedValue={ownerHighlight()} onHighlightChange={setOwnerPicked} initialFocus={ownerFocus} focusScope={() => ownerPanel} onDismiss={() => setAssigning(null)} label={copy.assignTodo} placeholder={copy.switcherPlaceholder} empty={copy.noMatch} row={item => item.label} onSelect={value => {
          const id = assigning(); const owner = ownerMatches().find(owner => owner.id === value);
          setAssigning(null);

          if (id !== null && owner && props.todos.byId().get(id)?.done === false) void props.assign(id, owner.actor);
        }} />
      </section></Show>
</>;
};
