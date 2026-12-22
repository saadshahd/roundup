import { rowTypeahead } from "../ui/RowCollection";
import { captureFocus, layerHoldsKeys } from "../keys/focus";
import type { TodoRow } from "@contracts/todo/TodoRow";
import { createEffect, createSignal, untrack, type Accessor } from "solid-js";
import type { Actor } from "@contracts/Actor";
import type { ConnectedProject } from "../state/connectedProject";
import { ownersOnRail, sameOwner, type Owner } from "../shelf/scope";
import { createExtensionOwners } from "./extensionOwners";
import type { Advance } from "./choosing";
import type { TodosState } from "./state";
import { rowButtonOf } from "./triage";
import { registerKeys } from "../keys/registry";
import { CHORDS, TEXT_FIELDS } from "../keys/chords";
import { shelfKeyScope } from "../shelf/keys";

export const createOwnerAssignment = (source: {
  connected: ConnectedProject;
  todos: TodosState;
  advance: () => Advance | undefined;
  fail: (id: number, message: string | null) => void;
}) => {
  const [revealed, setRevealed] = createSignal<string | null>(null);
  const [arriving, setArriving] = createSignal<readonly string[]>([]);
  const [regrouped, regroup] = createSignal<{ id: number; owner: Actor | null; focus: ReturnType<typeof captureFocus> } | null>(null);
  const setRegrouped = (request: { id: number; owner: Actor | null; focus?: ReturnType<typeof captureFocus> } | null) => regroup(request && { ...request, focus: request.focus ?? captureFocus() });

  createEffect(() => {
    const request = regrouped();

    return [request, request && source.todos.byId().get(request.id)] as const;
  }, ([request, arrived]) => {
    if (!request || !arrived || !untrack(() => sameOwner(arrived.owner, request.owner))) return;

    const id = request.id;

    queueMicrotask(() => {
      const kept = document.activeElement;

      if (kept && kept !== document.body && kept.isConnected && !kept.closest("[role=menu]")) return (setRegrouped(null), setRevealed(null));

      const button = rowButtonOf(id);

      if (button) {
        request.focus(() => button.focus());
        setRegrouped(null);
        setRevealed(null);
      }
    });
  });

  createEffect(() => source.todos.all().map(todo => ({ id: todo.id, owner: todo.owner ? { ...todo.owner } : null })), (next, previous) => {
    if (!previous) return;

    const groups = untrack(() => next.filter(todo => {
      const was = previous.find(each => each.id === todo.id);

      return was && !sameOwner(was.owner, todo.owner);
    }).map(todo => ownersOnRail(source.connected).find(owner => sameOwner(owner.actor, todo.owner))?.id ?? "unassigned"));

    if (groups.length) {
      setArriving(groups);
      queueMicrotask(() => setArriving([]));
    }
  });

  const assign = async (id: number, owner: Actor | null) => {
    const focus = captureFocus();
    const advance = source.advance();
    const message = await source.todos.ask(id, { kind: "owner", asked: owner, base: source.todos.byId().get(id)?.owner ?? null }, () => source.connected.app.rpc("todo.assign", { id, owner }));

    source.fail(id, message);

    if (message === null && advance) await advance(focus);
    else if (message === null) {
      setRevealed(ownersOnRail(source.connected).find(each => sameOwner(each.actor, owner))?.id ?? "unassigned");
      regroup({ id, owner, focus });
    }
  };

  return { revealed, arrivals: arriving, setRevealed, setRegrouped, assign };
};

export const createOwnerKeys = (source: {
  connected: ConnectedProject;
  todos: TodosState;
  active: Accessor<boolean>;
  assign: (id: number, owner: Actor | null) => Promise<void>;
}) => {
  const owners = () => ownersOnRail(source.connected);

  const focused = (button: Element | null) => {

    if (!(button instanceof HTMLButtonElement) || !button.matches(".todo-row-button") || !button.closest(".todos-tab")) return undefined;
    const todo = source.todos.byId().get(Number(button.closest<HTMLElement>("[data-todo]")?.dataset.todo));

    return todo?.done === false ? todo : undefined;
  };

  const can = (event: KeyboardEvent) => source.active() && !rowTypeahead(event) && !event.repeat && !event.isComposing && !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey && focused(event.target instanceof Element ? event.target : null) !== undefined
    && !layerHoldsKeys();

  const action = CHORDS["todo.assign-slot"];

  registerKeys(shelfKeyScope, action.presses.map((press, at) => ({
    action, press, searchable: false as const, when: can,
    capture: (focus: Element | null) => {
      const todo = focused(focus);
      const target = owners().filter(owner => owner.actor?.kind === "agent")[at];

      return {
        label: target?.name ?? "",
        available: () => source.active() && focus?.isConnected === true && document.activeElement === focus && todo !== undefined && focused(focus)?.id === todo.id
          && target !== undefined && owners().some(owner => sameOwner(owner.actor, target.actor))
          && !sameOwner(source.todos.byId().get(todo.id)?.owner ?? null, target.actor),
        invoke: () => { if (todo && target) void source.assign(todo.id, target.actor); },
      };
    },
  })));

};

export const createOwnerPicker = (source: {
  todos: TodosState;
  when: (event: KeyboardEvent) => boolean;
  pick: (id: number, anchor: HTMLElement) => void;
}) => {
  registerKeys(shelfKeyScope, [{
    action: CHORDS["todo.assign"],
    when: source.when,
    capture: (focus) => {
      const row = focus instanceof HTMLElement && focus.closest(".row-head") && !focus.closest(".todo-row-actions") ? focus.closest<HTMLElement>("[data-shelf-row]") : null;
      const id = Number(row?.dataset.todo);
      const found = row && source.todos.byId().get(id);
      const anchor = focus instanceof HTMLElement && !focus.matches(TEXT_FIELDS) ? focus : null;

      return { available: () => !!found && !found.done && anchor !== null, invoke: () => { if (anchor) { source.pick(id, anchor); } } };
    },
  }]);
};

export const ownersToOffer = (connected: ConnectedProject, current: TodoRow | undefined, extensions: readonly Owner[] = []) => {
  const owners = ownersOnRail(connected).filter(owner => !current || !sameOwner(owner.actor, current.owner));
  const at = owners.findIndex(owner => owner.id === "unassigned");

  return [...owners.slice(0, at < 0 ? owners.length : at), ...extensions.filter(owner => !current || !sameOwner(owner.actor, current.owner)), ...owners.slice(at < 0 ? owners.length : at)];
};

export const createOwnersToOffer = (connected: ConnectedProject, current: () => TodoRow | undefined) => {
  const extensions = createExtensionOwners(connected);

  return () => ownersToOffer(connected, current(), extensions());
};
