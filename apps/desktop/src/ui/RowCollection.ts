import { createTypeahead } from "@ui-sdk/core";
import { createEffect, createMemo, createSignal, onCleanup, onSettled, untrack } from "solid-js";

type Row = { value: string; label: string };

export type RowSelection = {
  selectedValues: () => string[];
  isEmpty: () => boolean;
  isSelected: (value: string | null) => boolean;
  toggle: (value: string) => void;
  replace: (value: string | null) => void;
  setSelectedValues: (values: string[]) => void;
  clear: () => void;
};

const keys = new WeakMap<Element, (event: KeyboardEvent) => boolean>();

export const rowKey = (event: KeyboardEvent) => event.target instanceof Element
  && keys.get(event.target)?.(event) === true;

export const claimKeys = (element: Element, claims: (event: KeyboardEvent) => boolean) => { keys.set(element, claims); };

const FINDING = "[role=menu], [role=dialog], [role=alertdialog]";

const searches = new WeakMap<Element, (event: KeyboardEvent) => string | null>();

export const rowTypeahead = (event: KeyboardEvent) => event.target instanceof Element
  && searches.get(event.target)?.(event) != null;

const rowList = (items: readonly Row[]) => {
  const values = items.map(item => item.value);

  const neighbour = (value: string, step: number) => {
    const at = values.indexOf(value);

    return at === -1 ? null : values[at + step] ?? null;
  };

  return {
    items,
    firstValue: values[0] ?? null,
    lastValue: values.at(-1) ?? null,
    getValues: () => [...values],
    has: (value: string) => values.includes(value),
    getNextValue: (value: string) => neighbour(value, 1),
    getPreviousValue: (value: string) => neighbour(value, -1),
    getValueForKey: (value: string, key: string) => key === "Home" ? values[0] ?? null
      : key === "End" ? values.at(-1) ?? null
      : key === "ArrowUp" ? neighbour(value, -1)
      : key === "ArrowDown" ? neighbour(value, 1) : undefined,
    getValueRange: (from: string, to: string) => {
      const start = values.indexOf(from);
      const end = values.indexOf(to);

      return start === -1 || end === -1 ? [] : values.slice(Math.min(start, end), Math.max(start, end) + 1);
    },
  };
};

const createRowSelection = (): RowSelection => {
  const [chosen, setChosen] = createSignal<ReadonlySet<string>>(new Set(), { ownedWrite: true });
  const selectedValues = createMemo(() => [...chosen()]);
  const isEmpty = createMemo(() => chosen().size === 0);

  return {
    selectedValues, isEmpty,
    isSelected: value => value !== null && chosen().has(value),
    toggle: value => setChosen(previous => new Set(previous.has(value) ? [...previous].filter(each => each !== value) : [...previous, value])),
    replace: value => { if (value !== null) setChosen(new Set([value])); },
    setSelectedValues: values => setChosen(new Set(values)),
    clear: () => setChosen(new Set()),
  };
};

type Interaction = { onFocus?: (value: string) => void; onActivate: (value: string) => void };

export const createRowCollection = (items: () => Row[], interaction?: Interaction, retained?: RowSelection) => {
  const [mounted, setMounted] = createSignal(false);
  onSettled(() => { setMounted(true); });
  const collection = () => rowList(mounted() ? items() : []);
  const selection = retained ?? createRowSelection();
  const typeahead = createTypeahead(350);
  const results = new WeakMap<KeyboardEvent, string | null>();

  const search = (event: KeyboardEvent) => {
    if (event.isComposing || event.metaKey || event.ctrlKey || event.altKey || event.key.length !== 1 || event.key === " ") return null;

    if (!(event.target instanceof Element && event.target.closest(FINDING))) return null;

    if (results.has(event)) return results.get(event)!;
    const row = event.target instanceof HTMLElement ? event.target : null;
    const visible = collection().items;
    const found = typeahead(event.key, visible.map(item => item.label), visible.findIndex(item => item.value === row?.dataset.collectionValue));
    const value = visible[found]?.value ?? null;

    results.set(event, value);

    return value;
  };

  const rows = new Map<string, WeakRef<HTMLElement>>();

  let anchor: string | undefined;
  let pending: { value: string } | null = null;

  createEffect(collection, visible => {
    if (pending && !visible.has(pending.value)) pending = null;

    if (untrack(mounted)) for (const [value, row] of rows) if (!visible.has(value) && !row.deref()?.isConnected) rows.delete(value);
  });

  const complete = (request: { value: string }) => {
    const row = rows.get(request.value)?.deref();

    if (pending !== request || !row?.isConnected || !collection().has(request.value)) return;
    pending = null;
    row.focus({ preventScroll: true });
    row.scrollIntoView?.({ block: "nearest" });
  };

  const focusRow = (value: string | null | undefined) => {
    const request = pending = value == null ? null : { value };

    if (!request) return;
    interaction?.onFocus?.(request.value);
    complete(request);
  };

  const targetRow = (event: Event) => event.target instanceof Element ? event.target.closest<HTMLElement>("[data-collection-value]") : null;

  const click = (event: MouseEvent) => {
    const row = targetRow(event);
    const value = row?.dataset.collectionValue;

    if (!interaction || value === undefined || event.ctrlKey || !event.metaKey && !event.shiftKey) return;
    event.preventDefault(); event.stopPropagation();
    const visible = collection();

    if (!visible.has(value)) return;

    if (event.shiftKey) selection.setSelectedValues(anchor === undefined || !visible.has(anchor) ? [value] : visible.getValueRange(anchor, value));
    else { selection.toggle(value); anchor = value; }

    focusRow(value);
  };

  const actOnRow = (event: KeyboardEvent, value: string) => {
    const claim = () => { event.preventDefault(); event.stopPropagation(); };

    const visible = collection();

    if (event.metaKey && event.key.toLowerCase() === "a") {
      claim();
      selection.setSelectedValues(visible.getValues());

      return true;
    }

    if (event.metaKey) return false;

    const next = visible.getValueForKey(value, event.key);

    if (next !== undefined) {
      claim(); focusRow(next);

      return true;
    }

    if (event.key === "Enter" || event.key === " ") {
      claim();

      if (visible.has(value)) interaction?.onActivate(value);

      return true;
    }

    const match = search(event);

    if (match !== null) {
      claim();
      selection.replace(match); focusRow(match);

      return true;
    }

    return false;
  };

  const key = (event: KeyboardEvent) => {
    const value = targetRow(event)?.dataset.collectionValue;

    if (!interaction || value === undefined || event.ctrlKey || event.altKey || event.isComposing) return false;

    return actOnRow(event, value);
  };

  onCleanup(() => { pending = null; typeahead.reset(); });

  return {
    collection, selection, search, reset: typeahead.reset, click, tracked: () => rows.size,
    register: (row: HTMLElement, value: string) => {
      row.dataset.collectionValue = value;
      searches.set(row, search);

      if (interaction) {
        rows.set(value, new WeakRef(row)); keys.set(row, key);
        const request = pending;

        if (request?.value === value) {
          queueMicrotask(() => complete(request));
        }
      }
    },
  };
};

export const createMountedRows = (items: () => readonly Row[], interaction: Interaction, retained?: RowSelection) => {
  const mounted = new Map<string, HTMLElement>();

  const content = createRowCollection(() => items().filter(({ value }) => {
    const row = mounted.get(value);

    return row && !row.closest("[hidden], [inert], [disabled], [aria-disabled=true]");
  }), interaction, retained);

  const track = (value: string) => {
    let current: HTMLElement | undefined;

    onCleanup(() => { if (current && mounted.get(value) === current) mounted.delete(value); });

    return (row: HTMLElement) => {
      current = row;
      mounted.set(value, row);
      content.register(row, value);
    };
  };

  return { ...content, track, focus: (value: string) => mounted.get(value)?.focus() };
};
