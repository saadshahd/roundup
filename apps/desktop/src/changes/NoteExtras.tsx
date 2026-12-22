import { queueFocus } from "../keys/focus";
import { BusyButton } from "../ui/BusyButton";
import { For, Show } from "solid-js";
import { copy } from "./copy";
import { LABELS } from "./notes";
import type { FileComparison } from "@contracts/agent/FileComparison";
import type { Label, LineNote, NoteFormDraft } from "./notes";

export type Extras = { label: Label | null; replacement: string | null };

type Range = Pick<NoteFormDraft, "side" | "start" | "end">;

export const sourceOf = (comparison: FileComparison, range: Range) => {
  const content = comparison[range.side];

  if (content.kind !== "text" || content.text === "") return "";
  const result = content.text.split("\n");

  if (result.at(-1) === "") result.pop();

  return result.slice(Number(range.start) - 1, Number(range.end)).join("\n");
};

export const optionalOf = (extras: Extras) => {
  const picked: Pick<LineNote, "label" | "replacement"> = {};

  if (extras.label !== null) picked.label = extras.label;

  if (extras.replacement !== null) picked.replacement = extras.replacement;

  return picked;
};

export const extrasOf = (...from: (Pick<LineNote, "label" | "replacement"> | undefined)[]): Extras => ({ label: from.find(each => each?.label !== undefined)?.label ?? null, replacement: from.find(each => each?.replacement !== undefined)?.replacement ?? null });

const MOVES = ["side", "start", "end"];

export const changed = <T extends Range & Extras>(comparison: FileComparison, before: T, change: Partial<T>): T => {
  const after = { ...before, ...change };

  if (before.replacement === null || !MOVES.some(key => key in change)) return after;

  if (after.side === "old") return { ...after, replacement: null };

  return { ...after, replacement: before.replacement === sourceOf(comparison, before) ? sourceOf(comparison, after) : after.replacement };
};

export const suggestionOf = (comparison: FileComparison, fields: Range & Extras) => fields.side === "new" && fields.replacement !== null && fields.replacement !== sourceOf(comparison, fields) ? fields.replacement : null;

export const sameExtras = (left: Extras, right: Extras) => left.label === right.label && left.replacement === right.replacement;

export const LabelGroup = (props: { label: Label | null; edit: (change: Pick<Extras, "label">) => void }) => <div role="group" aria-label={copy.label} class="note-label">
  <For each={LABELS}>{each => <button type="button" data-button="quiet" aria-pressed={props.label === each ? "true" : "false"} onClick={() => props.edit({ label: props.label === each ? null : each })}>{copy.labels[each]}</button>}</For>
</div>;

export const LabelRow = (props: { fields: Range & Extras; comparison: FileComparison; edit: (change: Partial<Extras>) => void }) => <>
  <LabelGroup label={props.fields.label} edit={props.edit} />
  <Show when={props.fields.side === "new"}><button type="button" data-button="quiet" aria-pressed={props.fields.replacement !== null ? "true" : "false"} onClick={() => props.edit({ replacement: props.fields.replacement === null ? sourceOf(props.comparison, props.fields) : null })}>{copy.suggestChange}</button></Show>
</>;

export const ReplacementField = (props: { value: string | null; edit: (value: string) => void }) => <Show when={props.value !== null}><label class="note-field">{copy.replacement}<textarea class="note-input field-inline" rows={Math.min(12, Math.max(2, (props.value ?? "").split("\n").length))} spellcheck="false" autocorrect="off" autocapitalize="off" value={props.value ?? ""} maxlength={20000} onInput={event => props.edit(event.currentTarget.value)} /></label></Show>;

/** ⌘↵ saves a note form and Escape leaves it. */
export const noteFormKeys = (save: () => Promise<void>, leave: () => void) => ({
  onKeyDown: (event: KeyboardEvent) => {
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) { event.preventDefault(); void save(); }
    else if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); leave(); }
  },
  onSubmit: (event: Event) => { event.preventDefault(); void save(); },
});

export const NoteField = (props: { value: string; input: (text: string) => void; select: () => void; attach: (field: HTMLTextAreaElement) => void; selection: NoteFormDraft["selection"] | undefined }) =>
  <label class="note-field">{copy.note}<textarea class="note-input field-inline" rows={Math.min(12, Math.max(2, props.value.split("\n").length))} spellcheck="false" autocorrect="off" autocapitalize="off" value={props.value} maxlength={20000} onInput={event => props.input(event.currentTarget.value)} onSelect={() => props.select()} ref={element => {
    props.attach(element);
    queueFocus(() => {
      if (!element.isConnected) return;
      element.focus();

      const selection = props.selection;

      if (selection) element.setSelectionRange(selection.start, selection.end, selection.direction);
    });
  }} /></label>;

export const NoteActions = (props: { disabled: boolean; save: () => Promise<void> }) =>
  <div class="diff-actions"><p class="note-hint">{copy.saveHint}</p><BusyButton kind="quiet" type="submit" disabled={props.disabled} busyLabel={copy.saving} onClick={event => {
    event.preventDefault();

    return props.save();
  }}>{copy.save}</BusyButton></div>;
