import "./Field.css";
import { makeEventListener } from "@solid-primitives/event-listener";
import { Command, CommandEmpty, CommandInput, CommandItem, CommandList } from "@ui-sdk/solid/command";
import { useFieldControl } from "@ui-sdk/solid/field";
import { Field } from "./Field";
import { captureFocus } from "../keys/focus";
import "./Combobox.css";
import "./Select.css";
import { createSignal, createUniqueId, For, onSettled, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import { Popover } from "./Popover";
import Check from "@lucide/solid/icons/check";
import ChevronDown from "@lucide/solid/icons/chevron-down";
import { copy } from "./copy";

type ComboboxItem = { value: string; label: string };

const Root = (props: {
  items: readonly ComboboxItem[];
  highlightedValue: string | null;
  onHighlightChange: (value: string | null) => void;
  inputValue: string;
  inputRef?: (input: HTMLInputElement) => void;
  initialFocus?: ReturnType<typeof captureFocus>;
  onDismiss?: () => void;
  focusScope?: () => HTMLElement | undefined;
  onInput: (text: string) => void;
  onSelect: (value: string) => void;
  label: string;
  placeholder: string;
  empty: JSX.Element;
  row: (item: ComboboxItem) => JSX.Element;
  autoFocus?: boolean;
}) => {
  const dismiss = props.onDismiss ?? Popover.dismiss();
  const contains = (target: EventTarget | null, input: HTMLElement) => target instanceof Node && untrack(() => props.focusScope?.() ?? input.closest(".app-combobox"))?.contains(target) === true;

  const initialFocus = props.initialFocus ?? Popover.initialFocus() ?? captureFocus();
  let input: HTMLInputElement | undefined;

  const highlighted = () => (props.items.find(item => item.value === props.highlightedValue) ?? props.items[0])?.value ?? null;

  const pick = (value: string) => {
    const focus = captureFocus();

    props.onSelect(value);

    if (props.autoFocus === false) return;
    requestAnimationFrame(() => focus(() => { if (input?.isConnected && !input.closest("[hidden], [inert]")) input.focus({ preventScroll: true }); }));
  };

  const jumpToEdge = (event: KeyboardEvent) => {
    if (event.ctrlKey || event.isComposing) return;
    const edge = event.key === "Home" ? props.items[0] : props.items.at(-1);

    event.preventDefault();

    if (edge) props.onHighlightChange(edge.value);
  };

  const pickHighlighted = (event: KeyboardEvent) => {
    const value = highlighted();

    if (event.shiftKey || event.isComposing || value === null) return;

    event.preventDefault();
    pick(value);
  };

  const keys = new Map<string, (event: KeyboardEvent) => void>([
    ["Escape", event => { event.preventDefault(); event.stopPropagation(); dismiss?.(); }],
    ["Home", jumpToEdge],
    ["End", jumpToEdge],
    ["Tab", pickHighlighted],
  ]);

  onSettled(() => {
    const element = input;

    if (!element) return;
    const signal = initialFocus.signal(target => contains(target, element));
    const cancel = () => dismiss?.();
    // listener-owner: onSettled refuses onCleanup, so the cleanup it returns removes this.
    signal.addEventListener("abort", cancel, { once: true });

    if (signal.aborted) queueMicrotask(() => { if (element.isConnected) cancel(); });
    const frame = props.autoFocus === false ? undefined : requestAnimationFrame(() => initialFocus(() => { if (element.isConnected) element.focus({ preventScroll: true }); }));

    return () => {
      signal.removeEventListener("abort", cancel);

      if (frame !== undefined) cancelAnimationFrame(frame);
    };
  });

  makeEventListener(document, "focusin", event => { if (input && !contains(event.target, input)) dismiss?.(); });

  return <Command class="app-combobox" value={highlighted()} loop filter={false} query={props.inputValue} onAction={pick}
    onValueChange={(value, details) => { if (details.reason === "item-hover") details.cancel(); else props.onHighlightChange(value); }}
    onQueryChange={(query, details) => { if (details.reason === "escape-key") details.cancel(); else props.onInput(query); }}>
    <CommandInput class="app-combobox-input" aria-label={props.label} placeholder={props.placeholder} spellcheck="false" autocorrect="off" autocapitalize="off"
      onKeyDown={event => keys.get(event.key)?.(event)} ref={element => {
        input = element;
        props.inputRef?.(element);
      }} />
    <CommandEmpty class="app-combobox-empty">{props.empty}</CommandEmpty>
    <CommandList class="app-combobox-list">
      <For each={props.items}>{item => <CommandItem value={item.value} data-value={item.value} label={item.label} class="app-combobox-item" tabindex={-1}>
        {props.row(item)}
      </CommandItem>}</For>
    </CommandList>
  </Command>;
};

const Picker = (props: { quiet?: boolean; disabled?: boolean; label: string; value: string; savedLabel?: string; items: readonly ComboboxItem[]; onSelect: (value: string) => void }) => {
  const field = useFieldControl();
  const control = field?.props({});
  const caption = createUniqueId();
  const valueId = createUniqueId();
  const [open, setOpen] = createSignal(false);
  const [query, setQuery] = createSignal("");
  const [highlight, setHighlight] = createSignal<string | null>(null);
  let input: HTMLInputElement | undefined;
  let content: HTMLDivElement | undefined;
  const chosen = () => props.items.find(item => item.value === props.value);
  const items = () => props.items.filter(item => item.label.toLocaleLowerCase().includes(query().toLocaleLowerCase()));

  return <div class="app-select"><span id={caption} class="app-combobox-label">{props.label}</span><Popover.Root open={open()} onOpenChange={({ open }) => { setOpen(open); setQuery(""); setHighlight(null); }} initialFocusEl={() => input}>
    <Popover.Trigger {...control} disabled={props.disabled || (field?.disabled() ?? false)} class={props.quiet ? undefined : "app-select-trigger"} data-button={props.quiet ? "quiet" : undefined} aria-labelledby={props.quiet ? undefined : `${caption} ${valueId}`} aria-label={props.quiet ? props.label : undefined}>
      <span id={valueId} class={chosen() ? "app-picker-value" : undefined}>{chosen()?.label ?? props.savedLabel ?? props.label}</span>
      {!props.quiet && <ChevronDown aria-hidden="true" class="app-select-mark" size={16} />}
    </Popover.Trigger>
    <Popover.Content ref={element => { content = element; }} class="choice-picker" aria-label={props.label} side="bottom" align="start">
      <Field.Root><Root focusScope={() => content} onDismiss={() => setOpen(false)} items={items()} highlightedValue={highlight()} onHighlightChange={setHighlight} inputValue={query()} inputRef={element => { input = element; }} onInput={setQuery}
        onSelect={value => { props.onSelect(value); setOpen(false); }} label={props.label} placeholder={props.label} empty={copy.noMatch} row={item => <>{item.label}{item.value === props.value && <Check class="app-choice-check" aria-hidden="true" size={16} />}</>} /></Field.Root>
    </Popover.Content>
  </Popover.Root></div>;
};

export const Combobox = { Root, Picker };
