import { captureFocus } from "../keys/focus";
import { onSettled } from "solid-js";
import type { JSX } from "@solidjs/web";
import { ShelfRow } from "./ShelfRow";

export const EntryRow = (props: {
  glyph: JSX.Element;
  label: string;
  placeholder: string;
  class: string;
  initial?: { text: string; selection: { start: number; end: number; direction: "forward" | "backward" | "none" } | null };
  onEdit?: (field: HTMLInputElement) => void;
  onSubmit: (text: string) => void;
  onClose: (reason: "enter" | "escape" | "blur") => void;
}) => {
  let input!: HTMLInputElement;

  onSettled(() => {
    const list = new ResizeObserver(() => input.scrollIntoView({ block: "nearest" }));

    const focus = captureFocus(true);
    queueMicrotask(() => {
      focus(() => input.focus());
      input.scrollIntoView({ block: "nearest" });
      const section = input.closest("section");

      if (section) list.observe(section);
    });

    return () => list.disconnect();
  });

  return (
    <ShelfRow data-editing="true" glyph={props.glyph} class={`entry-row ${props.class}`}>
      <input spellcheck="false" autocorrect="off" autocapitalize="off"
        type="text"
        class="entry-field field-inline"
        aria-label={props.label}
        placeholder={props.placeholder}
        ref={(field) => {
          input = field;
          field.value = props.initial?.text ?? "";

          if (props.initial?.selection) {
            const selection = props.initial.selection;
            field.setSelectionRange(selection.start, selection.end, selection.direction);
          }
        }}
        onInput={(event) => props.onEdit?.(event.currentTarget)}
        onSelect={(event) => { if (event.currentTarget.isConnected) props.onEdit?.(event.currentTarget); }}
        onKeyDown={(key) => {
          const field = key.currentTarget;

          props.onEdit?.(field);

          if (key.key === "Escape") props.onClose("escape");
          else if (key.key !== "Enter") return;
          else if (field.value.trim() === "") props.onClose("enter");
          else {
            props.onSubmit(field.value.trim());
            field.value = "";
          }
        }}
        onBlur={(event) => {
          if (event.currentTarget.value.trim() === "") props.onClose("blur");
        }}
      />
    </ShelfRow>
  );
};
