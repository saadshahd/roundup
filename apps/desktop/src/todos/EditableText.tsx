import { plainFailure } from "../app/refusalCopy";
import { makeEventListener } from "@solid-primitives/event-listener";
import { bindLayer } from "@ui-sdk/core";
import { outcomeOf } from "../app/seam";
import { applying } from "../app/pending";
import { captureFocus } from "../keys/focus";
import { queueFocus } from "../keys/focus";
import { Editable } from "../ui/Editable";
import { markRenamed, RenameMark, RenameShell } from "../ui/RenameShell";
import { copy } from "./copy";
import { createBodySaver, type Saving } from "./bodySaver";
import * as v from "valibot";
import type { Todo } from "@contracts/todo/Todo";
import type { Change } from "@contracts/todo/Change";
import { useConnectedProject } from "../state/connectedProject";
import { createDraftField, type Sent } from "../state/draftField";
import { doesClearTodoFailure } from "../app/failureOf";
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";
import { lazyOnIdle } from "../app/idleChunks";
import { createEffect, createMemo, createSignal, Loading, onCleanup, Show, untrack } from "solid-js";

import type { PadEditorHandle } from "../pads/PadRichEditor";
import "../pads/styles.css";

const PadRichEditor = lazyOnIdle("pad.editor", () => import("../pads/PadRichEditor").then(module => module.default));

export const formSchema = v.strictObject({ text: v.string(), base: v.string(), home: v.optional(v.nullable(v.string()), null), expected_change: v.nullable(v.number()), title: v.string(), body: v.string(), blockers: v.array(v.string()), done: v.boolean() });

export const creationSchema = v.strictObject({ title: v.string(), home: v.nullable(v.string()), owner: v.optional(v.nullable(v.string()), null) });

export const blockerSchema = v.strictObject({
  title: v.string(), body: v.string(), done: v.boolean(), blockers: v.array(v.string()), baseBlockers: v.array(v.string()), expected_change: v.nullable(v.number()),
  home: v.optional(v.nullable(v.string()), null), originalTitle: v.string(), originalBody: v.string(), originalDone: v.boolean(), originalBlockers: v.array(v.string()), originalChange: v.nullable(v.number()),
  action: v.picklist(["add", "remove"]), blocker: v.number(),
});

// Shared recovery also retains older title/text/choice snapshots for inspection, without an editable base.
export const commentSchema = v.strictObject({ text: v.string() });

const snapshotSchema = v.strictObject({ title: v.string(), body: v.optional(v.string()), choices: v.optional(v.array(v.string())) });

export const todoDraftSchema = v.union([creationSchema, formSchema, blockerSchema, snapshotSchema, commentSchema]);

type Editing = { form: v.InferOutput<typeof formSchema>; text: string; recovered: boolean; selection: { start: number; end: number; direction: "forward" | "backward" | "none" } | null };

/** A saved title plays the highlight (U8132b); a body saves without one. */
const markTitle = (name: string, id: Todo["id"]) => { if (name === "title") markRenamed(`todo:${id}`); };

/** The title's highlight, and its frame and check while it is edited (U8132). */
const TitleRename = (props: { todo: Todo; editing: boolean; changed: boolean; save: () => void }) => <>
  <RenameMark object={`todo:${props.todo.id}`} />
  <Show when={props.editing}><RenameShell changed={props.changed} save={props.save} /></Show>
</>;

/** Leaving toward a Close, recovery or navigation control, or out of the Drawer, keeps the draft without sending it. */
const keepsDraft = (target: EventTarget | null) => target instanceof Element && (!!target.closest(".close, [data-dismiss-failure], [data-todo-navigation], .rename-shell") || !target.closest(".drawer"));

/** A failure carries the save count it belongs to and hides once that count moves on. */
export const createSavedFailure = (count: () => number): [() => string | null, (message: string | null) => void] => {
  const [kept, keep] = createSignal<{ message: string; saved: number } | null>(null);

  const shown = () => {
    const current = kept();

    return current && current.saved === count() ? current.message : null;
  };

  return [shown, message => keep(message === null ? null : { message, saved: count() })];
};

export type Unapplied = Extract<Sent<unknown>, { kind: "refused" | "unknown" }>;

/** What the user reads when a send ends without its change applied. */
export const sentFailure = (sent: Unapplied) => sent.kind === "refused" ? plainFailure(sent.error) : copy.draftStatus.unknown;

/** A failed save, or a draft the Project could not keep for a reload, says so in a toast; the text itself stays in its field. */
export const useTodoDraftFailure = (object: () => string, active: () => boolean, saved?: () => number): void => {
  const { drafts, project, events } = useConnectedProject();
  const [failure, setFailure] = createSavedFailure(() => saved?.() ?? 0);
  onCleanup(events.subscribe(event => {
    if (doesClearTodoFailure(event, Number(object()))) setFailure(null);
  }));
  const surface = copy.draftSurface("todos");
  const records = () => drafts.recoverable().filter(draft => draft.destination.surface === "todos" && draft.destination.object === object());

  const problem = () => {
    if (!active() && records().length === 0) return null;

    const found = drafts.problem();

    return found?.destination && found.destination.surface !== "todos" ? null : found;
  };

  const problemLine = dismissable(() => problem() ? copy.draftRetention(project.name, copy.draftSurface(surface), problem()!.cause) : null);

  createMessageToast({
    started: true,
    get message() { return failure() ?? problemLine.message(); },
    dismiss: () => failure() ? setFailure(null) : problemLine.dismiss(),
    get recover() { return problem() ? { run: () => drafts.retry(), label: copy.storageRetry } : undefined; },
  });

};

/** U8889c: a change made elsewhere to the field being edited is one toast while it holds, so no line comes and goes above the field. */
const createChangedElsewhereToast = (props: { editing: Editing | null; saving: Saving | null; captured: Change | undefined; todo: Todo }): void => {
  // The edit's own saves are not changes made elsewhere, and a line that came and went with each keystroke would move the body.
  const moved = (started: Editing) => {
    const own = props.saving?.of === started.form ? props.saving : null;

    if (own?.busy) return false;
    const known = own ? own.expected : started.form.expected_change;

    return props.captured !== undefined && (known === null || props.captured.seq > known);
  };

  const [dismissed, setDismissed] = createSignal<Editing | null>(null);

  createMessageToast({ started: true, notice: true, get message() { const started = props.editing;

    return started && dismissed() !== started && moved(started) ? copy.changedTodo(props.todo.title) : null; }, dismiss: () => setDismissed(props.editing) });
};

/** U5631: Crepe closes a block menu while the key is still on its way down, so only a listener ahead of the editor's sees whether Escape found one open: the text box names an open menu in `aria-controls`. */
const escapeFindsMenu = () => {
  let found = false;

  makeEventListener(window, "keydown", event => { found = event.key === "Escape" && event.target instanceof Element && event.target.hasAttribute("aria-controls"); }, { capture: true });

  return () => found;
};

/** The form a new edit starts from: the captured change's values, else the Todo's own. */
const formFrom = (todo: Todo, name: "title" | "body", change: Change | undefined): Editing["form"] => {
  const values = change?.after ?? todo;

  return { text: values[name], base: values[name], expected_change: change?.seq ?? null,
    home: todo.home, title: values.title, body: values.body, blockers: values.blockers.map(String), done: values.done };
};

/**
 * Double-click edits; leaving the field commits once, and only when the text differs from what the field started
 * with, so another Actor's change made meanwhile is never written back. A failed commit reopens the field with
 * the typed text.
 */
export const EditableText = (props: {
  todo: Todo;
  captured: () => Change | undefined;
  multiline: boolean;
  name: "title" | "body";
  saved?: () => number;
  onSaved?: () => void;
  onFailure?: (message: string | null, dismiss: () => void) => void;
  /** Resolves only after acknowledgement; the RPC error preserves refusal versus unknown acceptance. */
  commit: (text: string, expectedChange: number) => Promise<void>;
  /** The change a body's next autosave expects, read after each acknowledged save. */
  latest?: () => Promise<number | null>;
}) => {
  const connected = useConnectedProject();
  // The Drawer keys its body by Todo, so the field's destination never changes.
  const draftDestination = untrack(() => ({ surface: "todos", object: String(props.todo.id), recipient: props.name }));
  const draft = createDraftField(connected.drafts, draftDestination, formSchema);
  const [failure, setFailure] = createSavedFailure(() => props.saved?.() ?? 0);

  /** What opening an edit now gives: the form to edit, or why the retained work cannot be reopened. */
  const opening = (): { failure: string; editing: null } | { failure: null; editing: Editing } => {
    captureFocus(true);

    // Only work still the user's to edit reopens.
    const followed = draft.draft();
    const saved = followed?.status === "draft" || followed?.status === "failed" ? followed : undefined;
    const parsed = draft.value();

    if (saved && !parsed.success) return { failure: copy.draftRetention(connected.project.name, copy.draftSurface("todos"), "invalid"), editing: null };
    const form = saved && parsed.success ? parsed.output : formFrom(props.todo, props.name, props.captured());

    return { failure: null, editing: { form, text: form.text, recovered: saved !== undefined, selection: saved?.selection ?? null } };
  };

  const [retentionFailure, setRetentionFailure] = createSignal<string | null>(null);
  onCleanup(connected.events.subscribe(event => {
    if (doesClearTodoFailure(event, props.todo.id)) setFailure(null);
  }));
  const content = untrack(connected.drawer.content);
  let alive = true;
  onCleanup(() => { alive = false; });
  const [editing, setEditing] = createSignal<Editing | null>(null);
  const [typed, setTyped] = createSignal("");
  const [saving, setSaving] = createSignal<Saving | null>(null);

  createEffect(createMemo(() => editing() !== null && connected.drawer.content() === content), active => active ? connected.drafts.editor(draftDestination) : undefined);
  createEffect(failure, message => { untrack(() => props.onFailure?.(message, () => setFailure(null))); });

  let container: HTMLDivElement | undefined;
  const shown = () => container?.querySelector<HTMLElement>("p[tabindex], .todo-add-notes, .ProseMirror");
  let savedFocus: ReturnType<typeof captureFocus> | undefined;
  createEffect(createMemo(() => props.todo[props.name]), () => {
    const focus = savedFocus;

    if (props.name === "body") return;

    savedFocus = undefined;

    // The value change can run before Solid replaces Add notes with the saved prose.
    queueMicrotask(() => {
      if (alive && (document.activeElement === document.body || document.activeElement === shown()) && connected.drawer.content() === content) focus?.(() => shown()?.focus());
    });
  }, { defer: true });

  const startWith = () => {
    const next = opening();

    setRetentionFailure(next.failure);

    if (next.editing === null) return;

    setTyped(next.editing.form.text);
    setEditing(next.editing);
  };

  /** An acknowledged save clears the failure; when focus fell to the page, it returns to the shown text. */
  const acknowledge = (restoreFocus: boolean | undefined, retryFocus: ReturnType<typeof captureFocus>) => {
    if (!alive) return;
    setFailure(null); props.onSaved?.(); markTitle(props.name, props.todo.id);

    // A first body save replaces Add notes with prose after acknowledgement.
    if (restoreFocus && document.activeElement === document.body && connected.drawer.content() === content) retryFocus(() => shown()?.focus());
  };

  /** A save that did not apply shows why; a refused one reopens the field with its text, unless newer work took its place. */
  const refuse = (sent: Unapplied, retryFocus: ReturnType<typeof captureFocus>) => {
    savedFocus = undefined;

    if (!alive) return;
    setFailure(sentFailure(sent));

    if (sent.kind === "refused" && outcomeOf(sent.error) === "failed" && connected.drawer.content() === content && editing() === null && draft.draft()?.status === "failed"
      && (document.activeElement === null || document.activeElement === document.body || document.activeElement === shown())) retryFocus(startWith);
  };

  let save: (() => Promise<void>) | undefined;
  let key: ((event: KeyboardEvent) => void) | undefined;

  const bind = (started: Editing, element: HTMLElement, read: () => string, selection: () => Editing["selection"], focusField: () => void, yieldFocus?: () => void) => {
    const focus = captureFocus();
    queueMicrotask(() => { if (alive && !focus(focusField)) yieldFocus?.(); });

    const retain = () => {
      const selected = selection();

      const kept = draft.keep({ ...started.form, text: read() }, selected);

      draft.select(selected);

      return kept;
    };

    // Delayed selection events from an editor that closed must not resurrect a discarded revision.
    let left = false;
    const saver = createBodySaver({ form: started.form, read, props, draft, retain, open: () => !left, alive: () => alive, report: setFailure, track: setSaving, recovered: started.recovered });
    const select = () => { if (!left && element.isConnected && (read() !== started.form.base || started.recovered)) retain(); };

    const input = () => { if (!left) retain(); };

    const submit = async (destination?: EventTarget | null) => {
      if (left) return;
      left = true;
      const { saved, expected } = await saver.settled();

      if (read() === saved && !started.recovered) {
        setEditing(null);

        return;
      }

      const kept = retain();

      if (expected === null) {
        setFailure(copy.originalUnverified);
        left = false;

        return;
      }

      const submittedValue = read();
      const { status } = kept;
      const unsendable = copy.draftStatus[status];

      if (status !== "draft" && status !== "failed") {
        setFailure(unsendable);
        left = false;

        return;
      }

      // Save, Enter and blur are the user's Save: the field sends only now.
      draft.save();
      const commit = props.commit;
      const committing = () => applying(() => commit(submittedValue, expected));
      const sending = draft.send(committing);

      const restoreFocus = element.parentElement?.contains(document.activeElement)
        || (destination instanceof Node && element.parentElement?.contains(destination));

      setEditing(null);
      const retryFocus = captureFocus();

      if (restoreFocus) {
        savedFocus = captureFocus();
        queueFocus(() => shown()?.focus());
      }

      const sent = await sending;

      if (sent.kind === "skipped") {
        setFailure(unsendable);
        left = false;

        return;
      }

      if (sent.kind === "applied") acknowledge(restoreFocus, retryFocus);
      else refuse(sent, retryFocus);
    };

    key = event => {
      if (event.key === "Escape") {
        event.preventDefault(); event.stopPropagation();

        if (props.multiline) void saver.revert(); else if (read() !== started.form.base || started.recovered) retain();
        left = true; setEditing(null);
        queueFocus(() => shown()?.focus());
      } else if (event.key === "Enter" && !props.multiline) {
        event.preventDefault(); void submit();
      }
    };

    const blur = (target: EventTarget | null) => {
      if (left) return;

      if (read() !== started.form.base || started.recovered) retain();
      queueMicrotask(() => {
        if (!alive || connected.drawer.content() !== content || started.recovered
          || keepsDraft(target)) return;
        void submit(target);
      });
    };

    // Explicit Save authorizes restored work; restoration alone never resumes blur submission.
    save = submit;

    return { retain, change: () => { retain(); saver.schedule(); }, blur, select, input, submit, release: () => { left = true; }, keep: () => { if (!left && (read() !== started.form.base || started.recovered)) retain(); } };
  };

  const TitleField = () => {
    let input: HTMLTextAreaElement | undefined;
    let binding: ReturnType<typeof bind> | undefined;

    /** A press or a focus move away from the title saves it, unless the work is restored or the target is one that keeps a draft: those leave it open, kept. */
    const leave = (target: EventTarget | null) => {
      binding?.keep();

      if (!editing()?.recovered && !keepsDraft(target)) setEditing(null);
    };

    const cancel = () => { binding?.keep(); setEditing(null); queueFocus(() => shown()?.focus()); };

    createEffect(editing, started => {
      if (!started || !input) return;
      // The user's own event started this edit, so any later choice outranks it. The shown title gives up focus now, as the
      // title a field replaced did; an outranked editor closes before the library focuses its field a frame later.
      shown()?.blur();
      const field = input;

      const bound = bind(started, field, () => field.value, () => ({ start: field.selectionStart, end: field.selectionEnd, direction: field.selectionDirection }), () => {
        field.focus({ preventScroll: true });

        if (started.selection) field.setSelectionRange(started.selection.start, started.selection.end, started.selection.direction); else field.select();
      }, () => { if (!started.recovered && editing() === started) setEditing(null); });

      binding = bound;

      // A press outside names its target even when that target takes no focus. It moves focus once this handler has returned, and a refused
      // save reopens the field only if nothing outranks it, so the save starts after that move. Escape out of the field closes it like Escape in it.
      const release = bindLayer(field, { onDismiss: (reason, event) => {
        if (reason === "outside-press") { const target = event.target; setTimeout(() => leave(target)); }
        else if (reason === "escape-key") cancel();
      } });

      return () => { release(); bound.release(); };
    });

    return <Editable.Root edit={editing() !== null} activationMode="none" selectOnFocus={false} value={editing() ? typed() : props.todo[props.name]}
      submitMode="none" onValueChange={({ value }) => setTyped(value)} placeholder={copy.noField(props.name)}
      translations={{ edit: props.todo[props.name] || copy.noField(props.name) }}>
      <Editable.Area style={{ display: "grid", width: "100%" }}>
        <Editable.Preview asChild={preview => <p {...preview()} class={props.todo[props.name] === "" ? "light" : undefined} />} onDblClick={() => { if (!editing()) startWith(); }} onKeyDown={event => { if (event.key === "Enter" && !editing()) startWith(); }}
          style={{ "white-space": "pre-wrap", "overflow-wrap": "anywhere", overflow: "visible", "text-overflow": "clip", "min-height": "1.4em" }} />
        <Editable.Input asChild={field => <textarea {...field()} class="field-inline" rows={1} placeholder={props.todo[props.name]} ref={(element: HTMLTextAreaElement) => { input = element; }} />} spellcheck="false" autocorrect="off" autocapitalize="off"
          class="field-inline" aria-label={copy.title}
          onInput={event => {
            const field = event.currentTarget;

            if (/\n/.test(field.value)) field.value = field.value.replace(/\r?\n/g, " ");
            setTyped(field.value);
            binding?.input();
          }}
          onSelect={() => binding?.select()}
          // A focus move names its target; leaving for nothing (the window, a blur) is not leaving the field.
          onFocusOut={event => { if (event.relatedTarget) leave(event.relatedTarget); }}
          onKeyDown={event => {
            if (event.key === "Escape") {
              event.stopPropagation();

              if (!event.isComposing) cancel();
            } else if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); void save?.(); }
          }}
          style={{ "letter-spacing": "inherit", "line-height": "inherit", "text-align": "inherit", "white-space": "pre-wrap", "overflow-wrap": "anywhere", "min-height": "1.4em", "padding-block": "0", "padding-inline-start": "0", "border-width": "0", resize: "none", overflow: "hidden", "caret-color": "var(--accent)" }} /><TitleRename todo={props.todo} editing={props.name === "title" && editing() !== null} changed={typed().trim() !== "" && typed() !== props.todo.title && !editing()?.recovered} save={() => void save?.()} />
      </Editable.Area>
    </Editable.Root>;
  };

  const RichBody = (rich: { started?: Editing }) => {
    let host: HTMLDivElement | undefined;
    let handle: PadEditorHandle | undefined;
    let binding: ReturnType<typeof bind> | undefined;
    const started = rich.started;
    const closedMenu = escapeFindsMenu();
    createEffect(createMemo(() => props.todo.body), text => { if (!started) handle?.setText(text); });

    return <div ref={host} onFocusIn={event => { if (!started && event.target instanceof Element && event.target.matches(".ProseMirror")) startWith(); }} onDblClick={() => { if (!started) startWith(); }} onKeyDown={event => {
      // Escape closes an open block menu and nothing else (U5631). An untouched empty body returns to Add notes (U3732).
      if (event.key === "Escape" && closedMenu()) return event.stopPropagation();

      if (event.key === "Escape" && !(started && started.form.base === "" && !started.recovered && handle?.getText() === "")) { event.preventDefault(); event.stopPropagation(); }

      if (started) key?.(event);
      else if (event.key === "Enter") { event.preventDefault(); startWith(); }
    }}><Loading><PadRichEditor item="todo" text={started?.text ?? props.todo.body} readonly={false} autofocus={false} initialFocus={started ? captureFocus() : undefined} label={copy.body} source={{ get name() { return props.todo.title; }, get home() { return props.todo.home; } }}
      onChange={() => binding?.change()}
      onText={() => binding?.change()}
      onSelection={() => binding?.retain()}
      onBlur={target => { if (!(target instanceof Node && host?.contains(target))) binding?.blur(target); }}
      onReady={editor => {
        handle = editor;

        if (!started) {
          // Esc puts the saved body back while this editor is still loading: it starts from the text its Todo had then.
          editor.setText(props.todo.body);
          const focus = savedFocus;
          savedFocus = undefined;

          if (alive && connected.drawer.content() === content && (document.activeElement === document.body || document.activeElement === shown())) focus?.(() => editor.focus());

          return;
        }

        if (!host) return;
        binding = bind(started, host, () => handle!.getText() ?? started.text, () => handle!.selection(), () => {
          handle!.focus();

          if (started.selection) handle!.restoreSelection(started.selection);
        });
      }} /></Loading></div>;
  };

  createChangedElsewhereToast({ get editing() { return editing(); }, get saving() { return saving(); }, get captured() { return props.captured(); }, get todo() { return props.todo; } });

  // U7310d: a failed save shows as a toast.
  createMessageToast({ started: true, get message() { return retentionFailure() || (!props.onFailure && failure()); }, dismiss: () => retentionFailure() ? setRetentionFailure(null) : setFailure(null) });

  return (
    <div class="todo-editable" ref={container}>
    <Show when={props.multiline} fallback={<TitleField />}>
      <Show
        when={editing()}
        fallback={
          <Show
            when={props.todo.body === ""}
            fallback={<RichBody />}
          >
            {/* U3732: an empty body offers its own edit, where the body will read. */}
            <button data-button="quiet" type="button" class="word todo-add-notes" onClick={() => startWith()}>{copy.addNotes}</button>
          </Show>
        }
        keyed
      >
        {(started) => <RichBody started={started} />}
      </Show>
    </Show>
    </div>
  );
};
