import { createSignal, For, onSettled, Show, untrack } from "solid-js";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { copy } from "./copy";
import { anchorOf, type NoteStore } from "./notes";
import { notesPreview } from "./prompts";
import type { BoardView } from "./surface";

const Editor = (props: { store: NoteStore; at: { left: string; top: string } }) => (
  <Show when={props.store.editor()} keyed>
    {(draft) => {
      let field: HTMLTextAreaElement | undefined;

      onSettled(() => field?.focus());

      return (
        <form
          class="note-editor app-popover"
          style={props.at}
          onSubmit={(event) => {
            event.preventDefault();
            props.store.save(field?.value ?? "");
          }}
        >
          <textarea
            class="field-frame"
            ref={(element) => {
              field = element;
            }}
            aria-label={copy.note}
            placeholder={copy.notePlaceholder}
            value={untrack(() => draft.text)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.shiftKey) {
                event.preventDefault();
                props.store.save(field?.value ?? "");
              } else if (event.key === "Escape") {
                event.preventDefault();
                event.stopPropagation();
                props.store.close();
              }
            }}
          />
          <Show when={draft.noteId}>
            {(id) => (
              <IconButton aria-label={copy.removeThisNote} onClick={() => props.store.remove(id())}>
                <Icon name="trash" />
              </IconButton>
            )}
          </Show>
        </form>
      );
    }}
  </Show>
);

export const SelectionActions = (props: {
  store: NoteStore;
  selection: readonly string[];
  working: boolean;
  onPolish(): void;
}) => {
  const noted = () =>
    props.selection.length > 0 &&
    props.store.shown().some((note) => note.ids.join() === props.selection.join());

  return (
      <Show when={props.selection.length > 0 && props.store.editor() === null}>
        <div class="selection-actions">
          <Show when={!noted()}>
            <button
              type="button"
              aria-label={copy.note}
              onClick={() => props.store.open([...props.selection])}
            >
              <Icon name="note-plus" />
              {copy.note}
            </button>
          </Show>
          <button type="button" disabled={props.working} aria-busy={props.working ? "true" : "false"} onClick={() => props.onPolish()}>
            {copy.polish}
          </button>
        </div>
      </Show>
  );
};

export const NoteLayer = (props: {
  store: NoteStore;
  view: BoardView;
}) => {
  const at = (ids: readonly string[]) => {
    const anchor = anchorOf(ids, props.view.live);

    return anchor === null
      ? null
      : {
          left: `${(anchor.x + props.view.scrollX) * props.view.zoom}px`,
          top: `${(anchor.y + props.view.scrollY) * props.view.zoom}px`,
        };
  };

  return (
    <div class="note-layer">
      <For each={props.store.shown()}>
        {(note, index) => (
          <Show when={at(note.ids)}>
            {(place) => (
              <button
                type="button"
                class="note-pin"
                style={place()}
                aria-label={copy.pinLabel(index() + 1, note.text)}
                disabled={props.store.flying().has(note.id)}
                data-sending={props.store.flying().has(note.id) ? "" : undefined}
                onClick={() => props.store.open(note.ids, note)}
              >
                {index() + 1}
              </button>
            )}
          </Show>
        )}
      </For>
      <Show when={props.store.editor()}>
        {(draft) => <Editor store={props.store} at={at(draft().ids) ?? { left: "0px", top: "0px" }} />}
      </Show>
    </div>
  );
};

export const NotePill = (props: {
  store: NoteStore;
  notice: string;
  working: boolean;
  polished: boolean;
  onSend(): void;
  onUndo(): void;
}) => {
  const [listed, setListed] = createSignal(false);

  const status = () => {
    const outcome = props.store.outcome();

    if (props.notice !== "") return props.notice;

    if (props.working) return copy.polishing;

    if (props.store.flying().size > 0) return copy.sendingNotes(props.store.flying().size);

    if (outcome.kind === "sent") return copy.sentNotes(outcome.count);

    if (outcome.kind === "failed") return copy.failedNotes(outcome.count);

    if (outcome.kind === "unknown") return props.store.stillWaiting() ? copy.firstSendWaiting : copy.notesNoReply;

    if (props.polished) return copy.polished;

    return "";
  };

  const retry = () => ["failed", "unknown"].includes(props.store.outcome().kind);

  return (
    <Show when={props.store.shown().length > 0 || status() !== "" || props.polished}>
      <section class="board-notes" aria-label={copy.notesLabel}>
        <span role="status" data-board-status>
          {status()}
        </span>
        <Show when={props.store.shown().length > 0}>
          <button
            type="button"
            aria-expanded={listed() ? "true" : "false"}
            onClick={() => setListed((open) => !open)}
          >
            {copy.noteCount(props.store.shown().length)}
          </button>
          <IconButton
            aria-label={retry() ? copy.retry : copy.sendNotes}
            disabled={props.store.waiting().length === 0}
            onClick={props.onSend}
          >
            <Icon name={retry() ? "rotate-cw" : "send"} />
          </IconButton>
        </Show>
        <Show when={props.polished}>
          <button type="button" onClick={() => props.onUndo()}>
            {copy.undo}
          </button>
        </Show>
        <Show when={listed() && props.store.shown().length > 0}>
          <ul class="note-list" aria-label={copy.notesLabel}>
            <For each={props.store.shown()}>
              {(note, index) => (
                <li>
                  <span>{index() + 1}</span>
                  <span>{note.label}</span>
                  <span class="note-text">{note.text}</span>
                  <IconButton
                    aria-label={copy.removeNote(index() + 1)}
                    onClick={() => props.store.remove(note.id)}
                  >
                    <Icon name="x" />
                  </IconButton>
                </li>
              )}
            </For>
          </ul>
          <details>
            <summary>{copy.whatItGets}</summary>
            <pre>{notesPreview(props.store.shown())}</pre>
          </details>
        </Show>
      </section>
    </Show>
  );
};
