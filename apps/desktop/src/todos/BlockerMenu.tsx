import { createMemo, createSignal, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { TodoRow } from "@contracts/todo/TodoRow";
import { copy } from "./copy";
import { registerKeys } from "../keys/registry";
import { KindGlyph } from "../ink/KindGlyph";
import { kindOf } from "./todoView";
import { Icon } from "../ink/Icon";
import { Combobox } from "../ui/Combobox";
import { Popover } from "../ui/Popover";
import "./blockerMenu.styles.css";

export const BlockerMenu = (props: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  others: readonly TodoRow[];
  buttonRef: (button: HTMLButtonElement) => void;
  onPick: (id: number) => void;
  label?: string;
  icon?: JSX.Element;
  related?: readonly TodoRow[];
  onRemove?: (id: number) => void;
}) => {
  const [query, setQuery] = createSignal("");
  const [highlight, setHighlight] = createSignal<string | null>(null);
  let button: HTMLButtonElement | undefined;
  let menu: HTMLDivElement | undefined;

  const shown = createMemo(() => {
    const needle = query().trim().toLowerCase();

    return [...(props.related ?? []), ...props.others].flatMap(other => `#${other.id} ${other.title}`.toLowerCase().includes(needle) ? [{ value: String(other.id), label: other.title }] : []);
  });

  const highlighted = () => shown().some((item) => item.value === highlight()) ? highlight() : shown()[0]?.value ?? null;

  const close = () => {
    props.onOpenChange(false);
    setQuery("");
    setHighlight(null);
  };

  registerKeys({ kind: "layer", element: () => menu, active: () => props.open, modal: false }, [{
    chords: ["Escape"],
    run: () => { close(); button?.focus(); },
  }]);

  return <Popover.Root closeOnInteractOutside={false} open={props.open && (props.label !== undefined || props.others.length > 0)} onOpenChange={({ open }) => { if (!open) close(); }}>
    {/* oxlint-disable-next-line anti-slop/no-tooltip-bypass -- U171 requires a focusable disabled button to expose its reason as title. */}
    <Popover.Trigger render={(attributes) => <button {...attributes} data-button="add" type="button" aria-label={props.label} aria-disabled={!props.label && props.others.length === 0 ? "true" : undefined} title={!props.label && props.others.length === 0 ? copy.noOtherBlockers : undefined} class="word todo-blocker-trigger"
      ref={(element) => { button = element; props.buttonRef(element); }}
      onClick={() => { if (props.open) close(); else if (props.label || props.others.length > 0) props.onOpenChange(true); }}>
      {props.icon ?? <Icon name="plus" />}{props.label ?? copy.blockerWord}</button>} />
    <Popover.Content side="bottom" align="start" class="todo-blocker-menu">
      <div ref={(element) => { menu = element; }}>
      <Combobox.Root items={shown()} inputValue={query()} onInput={setQuery} highlightedValue={highlighted()} onHighlightChange={setHighlight}
        onSelect={(value) => { close();

 if (props.related?.some(todo => todo.id === Number(value))) props.onRemove?.(Number(value)); else props.onPick(Number(value)); }}
        label={props.label ?? copy.blockerWord.trim()} placeholder={copy.blockerPlaceholder} empty={copy.noMatch}
        row={(item) => <><Show when={[...(props.related ?? []), ...props.others].find(todo => todo.id === Number(item.value))}>{todo => <KindGlyph kind={kindOf(todo())} />}</Show><Show when={props.related?.some(todo => todo.id === Number(item.value))}><Icon name="check" /></Show><span class="todo-blocker-title">{item.label}</span><span class="mono light">#{item.value}</span></>} />
      </div>
    </Popover.Content>
  </Popover.Root>;
};
