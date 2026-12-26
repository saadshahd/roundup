import { StatusNote } from "../ink/MountedLine";
import { copy } from "./copy";
import { revisionOfSide } from "./fileState";
import { Tabs } from "../ui/Tabs";
import { createEffect, createSignal, onCleanup, untrack } from "solid-js";
import { extrasOf, changed, LabelRow, optionalOf, ReplacementField, sameExtras, sourceOf, suggestionOf, NoteActions, NoteField, noteFormKeys } from "./NoteExtras";
import type { Extras } from "./NoteExtras";
import type { FileComparison } from "@contracts/agent/FileComparison";
import type { LineNote, Notes, NoteFormDraft } from "./notes";

type Fields = Pick<NoteFormDraft, "side" | "start" | "end" | "text"> & Extras;

const unedited = (note: LineNote, fields: Fields) => fields.text === note.text && fields.side === note.side && fields.start === String(note.start) && fields.end === String(note.end) && sameExtras(fields, extrasOf(note));

type Selection = { side: "old" | "new"; start: number; end: number };

const fieldsOfNote = (editing: LineNote | undefined, selection: Selection) => ({ side: editing?.side ?? selection.side, start: String(editing?.start ?? selection.start), end: String(editing?.end ?? selection.end), text: editing?.text ?? "" });

const initialOf = (restored: NoteFormDraft | undefined, editing: LineNote | undefined, selection: Selection): Fields => {
  const { side, start, end, text } = restored ?? fieldsOfNote(editing, selection);

  return { side, start, end, text, ...extrasOf(restored, editing) };
};

const statusOf = (comparison: FileComparison, original: FileComparison, noteCount: number) => (comparison.oldPath !== original.oldPath || comparison.newPath !== original.newPath || comparison.base !== original.base || revisionOfSide(comparison.old) !== revisionOfSide(original.old) || revisionOfSide(comparison.new) !== revisionOfSide(original.new) ? copy.originalContextStatus : null) || (noteCount >= 200 ? copy.notesFull : copy.chooseLines) || null;

export const NoteForm = (props: { id: string; comparison: FileComparison; notes: Notes; selection: Selection; editing?: LineNote | undefined; recovered?: NoteFormDraft | undefined; close: () => void; focus?: ((active: boolean) => void) | undefined }) => {
  const restored = untrack(() => props.recovered ?? props.notes.form(props.id, props.comparison, props.editing?.id));
  const { editing, selection, shownComparison } = untrack(() => ({ editing: props.editing, selection: props.selection, shownComparison: props.comparison }));
  const comparison = restored?.comparison ?? editing?.comparison ?? shownComparison;
  const revision = restored?.revision ?? crypto.randomUUID();
  const replacing = restored?.replacing ?? editing?.id;

  const initial = initialOf(restored, editing, selection);

  const [fields, setFields] = createSignal(initial);
  let written = initial;
  const side = () => fields().side;
  const start = () => fields().start;
  const end = () => fields().end;
  const text = () => fields().text;
  const replacement = () => fields().replacement;
  let field: HTMLTextAreaElement | undefined;
  let disposed = false;
  const [active, setActive] = createSignal(false);
  let form: HTMLFormElement | undefined;

  createEffect(active, on => { form?.toggleAttribute("data-focused", on); });

  let closing = false;

  onCleanup(() => { disposed = true; props.focus?.(false); });

  const persist = () => {
    if (closing || disposed) return;

    props.notes.editForm(props.id, {
      revision, comparison, replacing: replacing ?? null, side: written.side, start: written.start, end: written.end, text: written.text, ...optionalOf(written),
      selection: field ? { start: field.selectionStart, end: field.selectionEnd, direction: field.selectionDirection } : restored?.selection ?? props.editing?.selection ?? null,
    });
  };

  const edit = (change: Partial<Fields>) => {
    written = changed(comparison, written, change);
    setFields(written);
    persist();
  };

  const lines = () => {
    const content = comparison[side()];

    if (content.kind !== "text" || content.text === "") return [];
    const result = content.text.split("\n");

    if (result.at(-1) === "") result.pop();

    return result;
  };

  const valid = () => text().trim() !== "" && start() !== "" && end() !== "" && Number.isInteger(Number(start())) && Number.isInteger(Number(end())) && Number(start()) >= 1 && Number(end()) >= Number(start()) && Number(end()) <= lines().length && (replacing !== undefined || props.notes.list(props.id).length < 200);

  const save = async () => {
    const submitted = text();

    if (!valid()) return;
    closing = true;
    const stored = await props.notes.save(props.id, { comparison, side: side(), start: Number(start()), end: Number(end()), source: sourceOf(comparison, fields()), text: text(), ...optionalOf({ label: fields().label, replacement: suggestionOf(comparison, fields()) }), selection: field ? { start: field.selectionStart, end: field.selectionEnd, direction: field.selectionDirection } : null }, replacing, revision);

    closing = stored && !disposed && text() === submitted;

    if (closing) props.close();
  };

  const leave = () => {
    const untouched = text().trim() === "" || (editing !== undefined && unedited(editing, fields()));

    if (untouched) void props.notes.discardForm(props.id, revision);
    props.close();
  };

  // SAFETY: relatedTarget is null or the Node focus moved to.
  return <form class="note-form" data-surface="diff" ref={form} aria-label={copy.lineNote} onFocusIn={() => { setActive(true); props.focus?.(true); }} onFocusOut={event => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) { setActive(false); props.focus?.(false); } }} {...noteFormKeys(save, leave)}>
    <Tabs.Root value={side()} onValueChange={({ value }) => edit({ side: value === "old" ? "old" : "new" })}>
      <Tabs.List aria-label={copy.noteSide}><Tabs.Trigger value="old">{copy.oldSide}</Tabs.Trigger><Tabs.Trigger value="new">{copy.newSide}</Tabs.Trigger></Tabs.List>
      <Tabs.Content value="old">{copy.selectOldLines}</Tabs.Content><Tabs.Content value="new">{copy.selectNewLines}</Tabs.Content>
    </Tabs.Root>
    <label>{copy.startLine}<input type="number" min="1" value={start()} onInput={event => edit({ start: event.currentTarget.value })} /></label>
    <label>{copy.endLine}<input type="number" min="1" value={end()} onInput={event => edit({ end: event.currentTarget.value })} /></label>
    <NoteField value={text()} input={text => edit({ text })} select={() => { if (written.text !== "" || restored || replacing !== undefined) persist(); }} attach={element => (field = element)} selection={restored?.selection ?? props.editing?.selection} />
    <LabelRow fields={fields()} comparison={comparison} edit={edit} />
    <ReplacementField value={replacement()} edit={text => edit({ replacement: text })} />
    <StatusNote text={statusOf(comparison, props.comparison, props.notes.list(props.id).length)} />
    <NoteActions disabled={!valid()} save={save} />
  </form>;
};
