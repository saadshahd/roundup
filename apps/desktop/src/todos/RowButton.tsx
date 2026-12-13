import { createEventListener } from "@solid-primitives/event-listener";
import { createSignal, untrack } from "solid-js";
import { modalOpen, registerKeys } from "../keys/registry";
import { CHORDS, CHORD_ROWS } from "../keys/chords";
import { copy } from "./copy";
import type { JSX } from "@solidjs/web";
import "./rowButton.styles.css";

/** A clickable row of the Shelf or a Drawer: plain text, no button chrome; a long title wraps under its `#`, not under the glyph; `hang={false}` is the Shelf's (U359), whose Glyph is its own column. */
export const RowButton = (props: { onClick: (event: MouseEvent) => void; pressed?: boolean | undefined; selectionActive?: boolean | undefined; children: JSX.Element; ref?: (row: HTMLButtonElement) => void; reorderable?: boolean; /** The button is the row's drag surface: a press on it and a move drag the row. */ dragSurface?: boolean; keysSuspended?: boolean; hang?: boolean; label?: string; onKeyDown?: (event: KeyboardEvent) => void; onOpen?: () => void; onRename?: () => void; /** U3709: the run for Tab (`false`) or ⇧Tab (`true`), or null where it is not this row's. */ nest?: ((out: boolean) => (() => Promise<string | null>) | null) | undefined; onNest?: ((run: () => Promise<string | null>) => void) | undefined; onPointerDown?: (event: PointerEvent) => void }) => {
  let button: HTMLButtonElement | undefined;
  const [surface, setSurface] = createSignal<HTMLButtonElement>();

  createEventListener(surface, "keydown", (event) => {
    if (event.target === event.currentTarget && !event.defaultPrevented && !props.keysSuspended) props.onKeyDown?.(event);
  });

  // One layer holds row commands and navigation: only the first eligible layer of a press is consulted.
  if (untrack(() => props.onKeyDown || props.nest || props.onOpen || props.onRename)) registerKeys({ kind: "layer", element: () => button, active: () => document.activeElement === button && !modalOpen(), modal: false }, [{
    chords: ["Meta+Enter", "ArrowUp", "ArrowDown", "Shift+ArrowUp", "Shift+ArrowDown", "Alt+ArrowUp", "Alt+ArrowDown", "Backspace", "Escape"],
    when: (event) => !props.keysSuspended && props.onKeyDown !== undefined && event.target === button
      && (event.altKey ? props.reorderable === true : props.pressed !== undefined)
      && ((event.key !== "Escape" && event.key !== "Backspace") || props.selectionActive === true),
    run: (event) => props.onKeyDown?.(event),
  }, ...CHORD_ROWS.filter(row => row.name === "todo.open-draft" || row.name === "rail.rename").map(action => ({
    action,
    searchable: false as const,
    when: (event: KeyboardEvent) => event.target === button && !props.keysSuspended
      && (action.name === "todo.open-draft" ? props.onOpen !== undefined : props.onRename !== undefined),
    capture: (focus: Element | null) => {
      const invoke = action.name === "todo.open-draft" ? props.onOpen : props.onRename;

      return {
        available: () => invoke !== undefined && focus === button && button?.isConnected === true
          && document.activeElement === button && !props.keysSuspended && !modalOpen(),
        invoke: () => invoke?.(),
      };
    },
  })), ...[false, true].map(out => ({
    action: CHORDS[out ? "todo.triage-unnest" : "todo.triage-nest"],
    searchable: false as const, repeat: true as const,
    when: (event: KeyboardEvent) => event.target === button && props.nest?.(out) != null,
    capture: (focus: Element | null) => {
      const run = props.nest?.(out);

      return {
        available: () => focus === button && button?.isConnected === true && document.activeElement === button
          && !props.keysSuspended && !modalOpen() && run != null && props.nest?.(out) != null,
        invoke: () => { if (run) props.onNest?.(run); },
      };
    },
  }))]);

  return (
    <button type="button" class="todo-row-button" data-drag-surface={props.dragSurface ? "" : undefined}
      onDblClick={() => props.onOpen?.()}
      onClick={(event) => props.onClick(event)} onPointerDown={(event) => props.onPointerDown?.(event)}
      aria-label={props.label} aria-description={props.reorderable ? copy.reorder : undefined} aria-pressed={props.pressed === undefined ? undefined : props.pressed ? "true" : "false"}
      style={props.hang === false ? undefined : { display: "block", "white-space": "pre-wrap", "padding-left": "var(--todo-row-indent)", "text-indent": "calc(-1 * var(--todo-row-indent))" }}
      ref={(element) => {
        button = element;
        setSurface(element);
        props.ref?.(element);
      }}>{props.children}</button>
  );
};
