import { plainFailure } from "../app/refusalCopy";
import { anchorBox } from "../ui/anchorBox";
import { movedTo } from "../state/rail";
import { applying } from "../app/pending";
import type { ConnectedProject } from "../state/connectedProject";
import type { SortableMove } from "../ui/sortable";
import { createSignal, Show, untrack } from "solid-js";
import { Combobox } from "../ui/Combobox";
import { Popover } from "../ui/Popover";
import { copy } from "./copy";
import { isMode } from "./layout";
import { captureFocus, queueFocus } from "../keys/focus";

export const MovePicker = (props: {
  target: { id: string; anchor: HTMLElement } | null;
  destinations: readonly { value: string; label: string }[];
  replacement?: (id: string) => HTMLElement | null | undefined;
  choose: (id: string, parent: string) => void;
  close: () => void;
}) => <Show when={props.target} keyed>{target => {
  const [query, setQuery] = createSignal("");
  const [highlight, setHighlight] = createSignal<string | null>(null);
  const items = () => props.destinations.filter(item => item.label.toLocaleLowerCase().includes(query().toLocaleLowerCase()));
  let panel: HTMLDivElement | undefined;
  const replacement = () => untrack(() => props.replacement?.(target.id));

  const close = () => {
    props.close();
    queueFocus(() => target.anchor.focus({ preventScroll: true }));
  };

  return <Popover.Root open closeOnInteractOutside finalFocusEl={() => target.anchor}
    onOpenChange={({ open }) => { if (!open) close(); }}>
    <Popover.Content side="bottom" align="start" anchor={{ getBoundingClientRect: () => untrack(() => anchorBox(target.anchor, replacement) ?? target.anchor.getBoundingClientRect()) }} class="choice-picker" ref={element => { panel = element; }} aria-label={copy.moveTo}>
      <Combobox.Root items={items()} inputValue={query()} onInput={setQuery}
        highlightedValue={items().some(item => item.value === highlight()) ? highlight() : items()[0]?.value ?? null} onHighlightChange={setHighlight}
        focusScope={() => panel} onDismiss={close}
        label={copy.moveTo} placeholder={copy.moveTo} empty={copy.noMatch} row={item => item.label}
        onSelect={parent => {
          close();
          // Return to the source row after unmount before the move captures focus ownership.
          queueMicrotask(() => props.choose(target.id, parent));
        }} />
    </Popover.Content>
  </Popover.Root>;
}}</Show>;

export const createMove = ({ app, rail, daemonExit }: Pick<ConnectedProject, "app" | "rail" | "daemonExit">, rowElement: (id: string) => HTMLElement | undefined) => {
  const [target, setTarget] = createSignal<{ id: string; anchor: HTMLElement } | null>(null);
  const destinations = () => rail.nodes.filter(node => node.kind === "workstream").map(node => ({ value: node.id, label: node.name }));
  const available = (id: string | undefined) => daemonExit() === null && rail.nodes.some(node => node.id === id && node.kind === "agent" && node.parent === null && !isMode(node)) && destinations().length > 0;

  const open = (id: string) => {
    const anchor = rowElement(id);

    if (anchor && available(id)) { anchor.focus(); setTarget({ id, anchor }); }
  };

  const move = async (params: SortableMove): Promise<void> => {
    const focus = rowElement(params.id) === document.activeElement ? captureFocus() : undefined;

    try {
      const base = rail.placeOf(params.id);
      const lift = rail.draw(tree => movedTo(tree, params.id, { parent: params.parent, index: params.index }));
      const result = await applying(() => app.rpc("rail.move", params));

      if (result.kind === "applied") rail.keepApplied(params.id, { parent: params.parent, index: params.index });
      lift();

      if (result.kind === "refused") throw result.error;

      if (result.kind === "pending" && base !== null) rail.keepAsked(params.id, { kind: "move", base, asked: { parent: params.parent, index: params.index } });
      rail.commandFailure.acknowledge(params.id);

      if (params.parent !== null) {
        if (rail.collapsed().has(params.parent)) rail.toggleCollapsed(params.parent);
        const node = rail.nodes.find(node => node.id === params.parent);

        rail.setSectionOpen(node?.kind === "workstream" ? "workstreams" : "agents", true);
      }

      await rail.settled();
      focus?.(() => rowElement(params.id)?.focus({ preventScroll: true }));
    } catch (error) {
      if (!(error instanceof Error)) throw error;
      rail.commandFailure.show(plainFailure(error), params.id, "rail", () => { void move(params); });
      focus?.(() => rowElement(params.id)?.focus({ preventScroll: true }));
    }
  };

  return { move, target, destinations, available, open, close: () => setTarget(null) };
};
