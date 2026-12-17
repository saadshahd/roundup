import { createEffect, createSignal, For, onCleanup, Show, untrack } from "solid-js";
import type { Actor } from "@contracts/Actor";
import { BusyButton } from "../ui/BusyButton";
import { Combobox } from "../ui/Combobox";
import { Popover } from "../ui/Popover";
import { Mentions } from "../ui/Mentions";
import { isSlashRow, SlashRowView } from "../ui/SlashRow";
import { createSessionCommands } from "../state/sessionCommands";
import { createSlashField } from "../ask/slashField";
import { createMessageToasts } from "../ink/messageToast";
import { useConnectedProject } from "../state/connectedProject";
import { isRunning } from "../rail/menu/agentRestart";
import { copy } from "./copy";
import { lastWriter, padNotesOf } from "./unsentNotes";
import type { NoteSend, PadNote } from "./unsentNotes";

/** U7705: select text, add a note, send it back quoting the selection. Nothing here writes the Pad. */
export const PadNotes = (props: { name: string; revision: () => number; selection: () => string; restoreFocus: () => void }) => {
  const connected = useConnectedProject();
  const store = padNotesOf(connected);
  const name = untrack(() => props.name);
  const [draft, setDraft] = createSignal<{ quote: string; revision: number; text: string } | null>(null);
  const [writer, setWriter] = createSignal<Actor | null>(null);

  let section: HTMLElement | undefined;
  let addButton: HTMLButtonElement | undefined;
  let saved = false;
  // The field anchors to the selection as it stood when the note began.
  let anchor: DOMRect | undefined;

  // HU32: a CI Agent whose Project has the note switch off takes no note, so no picker offers it. U68: a stopped Agent takes none either.
  const agents = () => connected.rail.nodes.filter(node => node.kind === "agent" && node.takes_notes !== false && isRunning(node, connected.rail.exitOf(node)));

  const receiver = () => {
    const actor = writer();

    return actor?.kind === "agent" ? agents().find(node => node.id === actor.id) : undefined;
  };

  // HU36: `/` in the note lists the commands and skills of the session its receiver, the Pad's last writer, runs.
  const commands = createSessionCommands(connected, () => receiver()?.id ?? null, copy.noteCommandSource);
  let noteField: HTMLTextAreaElement | undefined;

  const slash = createSlashField({ text: () => draft()?.text ?? "", rows: () => receiver() ? commands() : null, field: () => noteField, write: next => {
    const value = draft();

    if (value) setDraft({ ...value, text: next });
  } });

  // The receiver is the Pad's last writer; a rewrite by another Actor moves it.
  const loadWriter = () => connected.app.rpc("provenance.history", { item: `pad:${name}` }).then(history => setWriter(lastWriter(history)), () => setWriter(null));

  // Only a Pad with notes needs its receiver: opening a Pad reads nothing more.
  const hasNotes = () => store.list(name).length > 0;

  createEffect(() => hasNotes() || draft() !== null, has => { if (has) void loadWriter(); });
  onCleanup(connected.events.subscribe(event => { if (event.name === "pad.changed" && event.data.name === name && hasNotes()) void loadWriter(); }));

  // U8889b: a failed send is a toast per note; it goes when the user dismisses it or the note sends or leaves.
  const [dismissed, setDismissed] = createSignal<readonly NoteSend[]>([]);
  const failed = () => store.list(name).map(note => store.send(name, note.id)).filter(state => state.kind === "failed" && !dismissed().includes(state));

  createMessageToasts(failed, state => ({ started: true, message: state.kind === "failed" && state.text, dismiss: () => setDismissed(list => [...list, state]) }));

  const save = () => {
    const value = draft();

    if (!value || value.text.trim() === "") return;
    store.save(name, value.revision, value.quote, value.text);
    saved = true;
    setDraft(null);
    queueMicrotask(() => section?.querySelector<HTMLElement>(".pad-note:last-child .diff-actions button:last-child")?.focus());
  };

  const begin = () => {
    const selection = window.getSelection();
    const rect = selection?.rangeCount ? selection.getRangeAt(0).getBoundingClientRect?.() : undefined;

    anchor = rect && (rect.width > 0 || rect.height > 0) ? rect : addButton?.getBoundingClientRect();
    saved = false;
    setDraft({ quote: props.selection(), revision: props.revision(), text: "" });
  };

  // Escape, Close and an outside press hand focus back to the editor; a save puts it on the saved note.
  const close = () => {
    setDraft(null);

    if (!saved) props.restoreFocus();
  };

  const deliver = (note: PadNote, to: string) => {
    return store.deliver(connected.app, name, note, to);
  };

  return <Show when={draft() || props.selection() !== "" || store.list(name).length > 0}><section ref={section} class="pad-notes" aria-label={copy.padNotes}>
    <Show when={!draft() && props.selection() !== ""}>
      <button ref={addButton} type="button" data-button="quiet" onClick={begin}>{copy.addNote}</button>
    </Show>
    <Popover.Root open={draft() !== null} onOpenChange={({ open }) => { if (!open) close(); }} initialFocusEl={() => section?.ownerDocument.querySelector<HTMLElement>(".pad-note-form textarea")} finalFocusEl={() => null}>
      <Popover.Content class="pad-note-popover" aria-label={copy.padNote} anchor={{ getBoundingClientRect: () => anchor ?? new DOMRect() }} side="bottom" align="start">
        <Show when={draft()}>{value => <form class="pad-note-form" aria-label={copy.padNote} onSubmit={event => { event.preventDefault(); save(); }}>
          <blockquote class="pad-note-quote" aria-label={copy.padNoteQuote} tabindex="0">{value().quote}</blockquote>
          <Mentions.Root inputValue={value().text} onDismiss={slash.close} items={slash.items()} highlightedValue={slash.highlighted()} onHighlightChange={slash.setHighlighted} onSelect={slash.complete}>
            <label class="note-field">{copy.padNoteText}<Mentions.Field ref={(element: HTMLTextAreaElement) => { noteField = element; }} value={value().text} open={slash.items().length > 0} onKey={slash.escaped}
              onInput={event => { slash.typed(event.currentTarget); setDraft({ ...value(), text: event.currentTarget.value }); }} onSelect={event => slash.caret(event.currentTarget.selectionStart)} /></label>
            <Mentions.List label={copy.noteCommands} items={slash.items()} wide row={item => isSlashRow(item) ? <SlashRowView row={item} word={slash.word()} /> : item.label} />
          </Mentions.Root>
          <div class="diff-actions">
            <button type="button" data-button="quiet" onClick={close}>{copy.cancelNote}</button>
            <button type="submit" data-button="primary" disabled={value().text.trim() === ""}>{copy.saveNote}</button>
          </div>
        </form>}</Show>
      </Popover.Content>
    </Popover.Root>
    <Show when={store.list(name).length}>
      <div class="pad-note-list"><For each={store.list(name)}>{note => <article class="pad-note">
        <blockquote class="pad-note-quote" tabindex="0">{note.quote}</blockquote>
        <p class="note-text">{note.text}</p>
        <div class="diff-actions">
          <button type="button" data-button="quiet" aria-label={copy.removeNote} onClick={() => store.remove(name, note.id)}>{copy.removeNote}</button>
          <Show when={receiver()} fallback={<Combobox.Picker quiet label={copy.pickReceiver} value="" savedLabel={copy.sendNote} items={agents().map(node => ({ value: node.id, label: node.name }))} onSelect={to => { void deliver(note, to); }} />}>{node =>
            <BusyButton kind="quiet" busy={store.send(name, note.id).kind === "pending"} busyLabel={copy.sendingNote} onClick={() => deliver(note, node().id)}>{(store.send(name, note.id).kind === "failed" ? copy.retrySendNoteTo : copy.sendNoteTo)(node().name)}</BusyButton>}
          </Show>
        </div>
      </article>}</For></div>
    </Show>
  </section></Show>;
};
