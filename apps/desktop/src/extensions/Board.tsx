import "../ui/sortable.css";
import { createEffect, createMemo, createSignal, For, onCleanup, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import { DragDropManager, Draggable, Droppable, Feedback, KeyboardSensor, PointerSensor } from "@dnd-kit/dom";
import type { Tally } from "@contracts/extension_board/Tally";
import type { Column } from "@contracts/extension_board/Column";
import { Aside, StageGlyph } from "./parts";
import { pointerSensor } from "../ui/pointerSensor";

type Props = {
  columns: readonly Column[];
  aside: readonly Tally[];
  render: string;
  draggable: boolean;
  draw: (id: string) => JSX.Element;
  onDrop: (card: string, column: string) => void;
};

type Placed = { render: string; card: string; column: string };

export const Board = (props: Props): JSX.Element => {
  const [placed, setPlaced] = createSignal<Placed | undefined>();
  const parts = new Set<{ destroy: () => void }>();

  const manager = untrack(() => new DragDropManager({
    sensors: defaults => defaults.filter(sensor => sensor !== KeyboardSensor).map(sensor => sensor === PointerSensor ? pointerSensor() : sensor),
    plugins: defaults => defaults.map(plugin => plugin === Feedback ? Feedback.configure({ dropAnimation: null }) : plugin),
  }));

  // listener-owner: the drag manager's monitor, not a DOM target; the cleanup below unsubscribes it.
  const stop = manager.monitor.addEventListener("dragend", ({ canceled, operation: { source, target } }) => {
    if (canceled || !source || !target) return;

    const card = String(source.id);
    const column = String(target.id);
    const home = props.columns.find(each => each.cards.includes(card));

    if (!home || home.id === column) return;

    const render = props.render;

    props.onDrop(card, column);
    setTimeout(() => setPlaced({ render, card, column }));
  });

  onCleanup(() => {
    stop();

    for (const part of parts) part.destroy();

    manager.destroy();
  });

  const standing = createMemo(() => {
    const now = placed();

    return now?.render === props.render ? now : undefined;
  });

  const cardsOf = (column: Column): readonly string[] => {
    const now = standing();

    if (!now) return column.cards;

    const rest = column.cards.filter(id => id !== now.card);

    return now.column === column.id ? [...rest, now.card] : rest;
  };

  const card = (id: string): JSX.Element => {
    const node = props.draw(id);

    if (node instanceof HTMLElement) {
      const part = new Draggable({ id, element: node, disabled: !props.draggable }, manager);

      createEffect(() => props.draggable, draggable => { part.disabled = !draggable; });
      parts.add(part);
      onCleanup(() => { parts.delete(part); part.destroy(); });
    }

    return node;
  };

  const zone = (id: string) => {
    let part: Droppable | undefined;

    onCleanup(() => {
      if (!part) return;

      parts.delete(part);
      part.destroy();
    });

    return (element: HTMLElement) => {
      part = new Droppable({ id, element }, manager);
      parts.add(part);
    };
  };

  return <div class="panel-columns" data-staged={props.columns.some(each => each.stage) ? "" : undefined} style={{ "--panel-columns": String(props.columns.length) }}>
    <For each={props.columns}>{column => <section class="panel-column" aria-label={column.title} ref={zone(column.id)}>
      <header class="panel-column-head">
        <Show when={column.glyph}>{shade => <span class="panel-column-glyph" data-shade={shade()} aria-hidden="true" />}</Show>
        <Show when={column.stage}>{stage => <StageGlyph stage={stage()} />}</Show>
        <h3 class="panel-column-title">{column.title}</h3>
        <span class="panel-column-count">{cardsOf(column).length}</span>
      </header>
      <div class="panel-column-cards"><For each={cardsOf(column)}>{id => card(id)}</For></div>
    </section>}</For>
    <Show when={props.aside.length > 0}><Aside tallies={props.aside} /></Show>
  </div>;
};
