import { DrawerMaximisedContext } from "../drawer/DrawerHost";
import { SegmentGroup } from "../ui/SegmentGroup";
import { appSettings } from "../settings/preferences";
import { applying, SAVE_PAUSE_MS } from "../app/pending";
import { captureFocus, historyRegion, keepRegionFocus } from "../keys/focus";
import { CopyButton } from "../ui/CopyButton";
import * as v from "valibot";
import type { JSX } from "@solidjs/web";
import { IconButton } from "../ui/IconButton";
import type { ActivationSource } from "../keys/registry";
import { debounce } from "@solid-primitives/scheduled";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { Icon } from "../ink/Icon";
import { lazyOnIdle } from "../app/idleChunks";
import { createEffect, createMemo, createSignal, flush as commitWrites, Loading, onCleanup, Show, useContext, untrack, type Accessor } from "solid-js";
import { holdingPlace } from "../ui/holdPlace";
import type { Actor } from "@contracts/Actor";
import type { Pad } from "@contracts/pad/Pad";
import type { PadRow } from "@contracts/pad/PadRow";
import { OpenItem } from "../drawer/OpenItem";
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";
import { exportPad } from "./padExport";
import { useConnectedProject } from "../state/connectedProject";
import { failureOf } from "../app/failureOf";
import { createFailure } from "./failure";
import { outcomeOf, RpcError } from "../app/seam";
import { createDraftField } from "../state/draftField";
import { Walk } from "./Walk";
import { walkStorage } from "./walkStorage";
import { createPadReading } from "./padReading";

import { createSave, type Save } from "./padSave";
import { usePadList } from "./padList";
import { PadReadName, PadTitle } from "./PadTitle";
import { usePadRead } from "./padRead";
import { PadChangesView, usePadChanges } from "./PadChanges";
import { PadHead } from "./PadHead";
import { SharedLines, useSharing, written } from "../share/sharing";
import { wholeWord } from "./nameLine";
import type { PadEditorHandle } from "./PadRichEditor";
import { PadNotes } from "./PadNotes";
import { PadKeep } from "./PadKeep";
import "./styles.css";

const PadRichEditor = lazyOnIdle("pad.editor", () => import("./PadRichEditor").then(module => module.default));

/** The field only keeps and sends; this surface parses its own draft. */
const stored = v.record(v.string(), v.union([v.string(), v.number(), v.boolean(), v.null(), v.array(v.string())]));

const padDraft = v.pipe(
  v.object({
    originalName: v.string(), source: v.string(), base: v.string(),
    baseRevision: v.pipe(v.number(), v.integer(), v.minValue(1)),
    editorSource: v.optional(v.string()), document: v.optional(v.string()), editorCaret: v.optional(v.boolean()),
  }),
  v.check(value => value.document === undefined
    ? value.editorSource === undefined && value.editorCaret === undefined
    : value.editorSource !== undefined && value.editorCaret !== undefined),
);

const actorOf = (save: Save) => save.kind === "conflict" ? save.actor : save.kind === "sending" ? save.over ?? null : null;

const conflictText = (actor: Actor | "unknown" | null, nameOf: (actor: Actor) => string) =>
  actor === null ? "" : actor === "unknown" ? copy.padChanged : copy.changedBy + nameOf(actor);

const restoredSave = (changed: boolean, retained: boolean): Save =>
  changed ? { kind: "conflict", actor: "unknown", version: 0 } : retained ? { kind: "paused" } : { kind: "clean" };

/** Markdown can normalize live spaces and empty paragraphs; the editor's exact native draft is retained until acknowledgement, whenever its text cannot be mapped to source or no longer equals the one loaded. */
const nativeSnapshot = (editor: PadEditorHandle | undefined, text: string | null) =>
  editor && (text === null || !editor.unchanged()) ? editor.snapshot() : null;

/** The caret a Pad edit retains: the editor's, else the recovered draft's, else none. */
const caretOf = (editor: PadEditorHandle | undefined, recovered: { selection: ReturnType<PadEditorHandle["selection"]> | null } | undefined) =>
  editor?.selection() ?? recovered?.selection ?? null;

/** What a Pad edit retains: its source over the base it began from, and the editor's native document when it has one. */
const draftOf = (original: { name: string; base: string; revision: number }, source: string, snapshot: ReturnType<PadEditorHandle["snapshot"]> | null) => {
  const value = { originalName: original.name, source, base: original.base, baseRevision: original.revision };

  return snapshot ? { ...value, editorSource: snapshot.source, document: snapshot.document, editorCaret: snapshot.trailingCaret } : value;
};

const sameContent = (left: Pad, right: Pad) =>
  left.revision === right.revision &&
  left.text === right.text;

/** PW11: only the editor mounted at open restores a draft, a selection or a heading; the editor loads lazily, so text adopted before it was ready must still reach it. */
const adoptEditor = (
  ready: PadEditorHandle,
  from: { first: boolean; heading: string | undefined; editing: boolean; text: string; draft: { document?: string | undefined; editorCaret?: boolean | undefined } | undefined; recovered: { selection?: Parameters<PadEditorHandle["restoreSelection"]>[0] | null | undefined } | undefined | false },
  invalid: () => void,
) => {
  queueMicrotask(() => { if (from.heading !== undefined) ready.scrollToHeading(from.heading); });

  if (!from.editing) ready.setText(from.text);

  if (from.first && from.draft?.document !== undefined && !ready.restoreDocument(from.draft.document, from.draft.editorCaret ?? false)) invalid();

  if (from.first && from.recovered && from.recovered.selection) ready.restoreSelection(from.recovered.selection);
};

type Surface = { close: (source: ActivationSource) => void; reopen: (name: string) => void };

const retentionProblemOf = <P extends { destination?: { surface: string; object: string } | null | undefined }>(problem: P | null | undefined, destination: { surface: string; object: string }, invalid: boolean) =>
  problem && (!problem.destination || (problem.destination.surface === destination.surface && problem.destination.object === destination.object)) ? problem : invalid ? { cause: "invalid" } : null;

const PadBody = (props: {
  initialFocus: ReturnType<typeof captureFocus>;
  initial: Pad;
  pads: Accessor<readonly PadRow[]>;
  /** T27: a Todo's section link opens the Pad scrolled to this heading. */
  heading?: string | undefined;
  onLateFailure: (message: string) => void;
  onFailureCleared?: (() => void) | undefined;
  /** Successful pad.write reply for the captured original incarnation, even after closure; never an event echo or read recovery. */
  onAcknowledged?: ((incarnation: Pad["incarnation"], saved: Pad) => void) | undefined;
  /** `reopen`: the Pad took this name from its own title (U7641a); a surface keyed by name reopens on it. */
  surface: Surface; above?: JSX.Element; below?: JSX.Element;
}) => {
  const connected = useConnectedProject();
  const list = usePadList();
  const maximised = useContext(DrawerMaximisedContext), changes = usePadChanges(list, props.initial, () => props.pads(), message => actionFailure.show(message));
  const [width, setWidth] = createSignal(untrack(() => appSettings().padWidth));
  // The body opens on the Pad as it is now, read once.
  const { name, ...opened } = untrack(() => ({ name: props.initial.name, incarnation: props.initial.incarnation, text: props.initial.text, revision: props.initial.revision }));
  const destination = { surface: "pads", object: opened.incarnation, recipient: null };
  const ownDrafts = () => connected.drafts.list().filter(draft => draft.destination.surface === destination.surface && draft.destination.object === destination.object);
  // The body reopens the draft it opened with, read once.
  const retained = untrack(() => ownDrafts().at(-1));

  const parsed = retained ? v.safeParse(padDraft, retained.value) : null;
  const field = createDraftField(connected.drafts, destination, stored, retained);

  const draft = parsed?.success ? parsed.output : undefined;
  const recovered = draft && retained;
  const source = draft ? draft.editorSource ?? draft.source : opened.text;
  const base = draft ? draft.base : opened.text;
  let sourceRevision = draft ? draft.baseRevision : opened.revision;
  let originalBase = base;
  let originalRevision = sourceRevision;
  const [invalid, setInvalid] = createSignal(Boolean(parsed && !parsed.success));

  const retentionProblem = () => retentionProblemOf(connected.drafts.problem(), destination, invalid());

  const sourceLabel = copy.copyField(copy.draftField("source").toLowerCase());

  const statusLabel = () => copy.draftIdentity(copy.currentDraft, copy.draftStatus[ownDrafts().at(-1)?.status ?? "draft"]);

  const changed = recovered && (base !== opened.text || sourceRevision !== opened.revision);
  const cycle = createSave(restoredSave(Boolean(changed), Boolean(retained)));
  const deleted = () => cycle.save().kind === "deleted";
  // A recovered draft awaits Resume even beside a conflict.
  const awaitingResume = () => cycle.save().kind === "paused" || field.recovered();
  const resumeBlocked = () => deleted() || invalid();

  const conflictActor = () => actorOf(cycle.save());

  const [pad, setPad] = createSignal(props.initial);
  const [shown, setShown] = createSignal(draft ? draft.source : source);
  const [origin, setOrigin] = createSignal(base);
  const [editing, setEditing] = createSignal(Boolean(recovered));

  createEffect(editing, (active) => active ? connected.drafts.editor(destination) : undefined);

  const conflictLabel = createMemo(() => conflictText(conflictActor(), connected.rail.nameOf));

  const actionFailure = createFailure();
  const sharing = useSharing();

  const note = dismissable(() => {
    const save = cycle.save();
    const problem = retentionProblem();

    if (save.kind === "deleted" && !save.byMe) return copy.padDeleted(name);

    if (problem) return copy.draftRetention(connected.project.name, copy.pad, problem.cause);

    return conflictActor() ? conflictLabel() : save.kind === "paused" ? statusLabel() : null;
  });

  let editor: PadEditorHandle | undefined;
  // U7705a: the selected text, as the editor gives it; a note reads it when asked for.
  const [selected, setSelected] = createSignal("");
  let pendingActor: Actor | null = null;
  let closed = false;
  let finalDraft: string | null | undefined;
  const saveAfterPause = debounce(() => void save(), SAVE_PAUSE_MS);

  /** `typing`: the user is editing, which a change handler knows before `editing` shows it. */
  const capture = (typing = editing()) => {
    if (closed || invalid() || (recovered && !editor)) return;
    const text = currentDraft();
    const snapshot = nativeSnapshot(editor, text);

    if (text === null) actionFailure.show(copy.padSourceMappingFailed, "source-mapping");

    if ((text === null && !snapshot) || (!typing && text === origin())) return;
    field.keep(draftOf({ name, base: originalBase, revision: originalRevision }, text ?? snapshot!.text, snapshot), caretOf(editor, recovered));
  };

  /** Moves the source and its dirty/clean baseline together so a resolved change cannot remain a conflict. */
  const settle = (next: Pad) => {
    saveAfterPause.clear();
    cycle.send({ kind: "settled" });
    setEditing(false);
    sourceRevision = next.revision;
    originalRevision = next.revision;
    originalBase = next.text;
    setOrigin(next.text);
    setShown(next.text);
    editor?.setText(next.text);
    actionFailure.clear();
  };

  /** The baseline always moves to the last loaded or saved text, even mid-edit, so a later dirty-check stays correct; the field itself only follows while the user is not typing, or their keystrokes would vanish. */
  const adopt = (next: Pad) => {
    setPad({ ...next });
    sourceRevision = next.revision;
    setOrigin(next.text);

    if (!closed && (!editing() || currentDraft() === next.text)) settle(next);
  };

  const currentDraft = () => finalDraft !== undefined ? finalDraft : editor ? editor.getText() : shown();

  onCleanup(
    connected.events.subscribe((event) => {
      if (event.name === "pad.changed" && event.data.name === name) pendingActor = event.actor;
    }),
  );

  createEffect(
    () => props.pads(),
    (listed) => untrack(() => {
      const current = listed.find((entry) => entry.name === name);

      const actor = pendingActor;
      pendingActor = null;

      if (!current || current.incarnation !== destination.object) {
        saveAfterPause.clear();
        cycle.send({ kind: "gone", byMe: false });
        actionFailure.clear();
        props.onFailureCleared?.();

        return;
      }

      // Its RPC reply owns acknowledgement; an echo must not erase an undo back to the old baseline. An unseen outside edit stays a conflict.
      const sending = cycle.send(deleted() && pad().text !== origin() ? { kind: "back", unseen: { actor: "unknown", version: cycle.next() } } : { kind: "back" });

      if (current.revision === pad().revision) return;

      // A list row carries no text, so a Revision this Drawer has not seen is read.
      void connected.app.rpc("pad.read", { name, touch: false }).then(full => {
        if (closed || sameContent(full, pad())) return;

        setPad({ ...full });

        if (sending.kind === "sending" && actor?.kind === "user" && full.text === sending.text) return;

        if (currentDraft() === origin()) settle(full);
        else { saveAfterPause.clear(); cycle.send({ kind: "external", actor: actor ?? conflictActor() ?? "unknown", version: cycle.next() }); }
      }, () => {});
    }),
    { defer: true },
  );

  onCleanup(() => {
    // Snapshot before the lazy editor is destroyed; any queued write keeps this Pad's name and RPC connection.
    capture();
    finalDraft = currentDraft();
    closed = true;
    void save();
    const message = actionFailure.message();

    if (!deleted() && message) props.onLateFailure(message);
  });

  /** A call that fails after the Drawer closed has no ✕ line to land on, so it goes to the Shelf's. */
  const act = async (work: () => Promise<void>) => {
    const message = await failureOf(work);

    if (message === null) return;

    if (closed) props.onLateFailure(message);
    else actionFailure.show(message);
  };

  /** A refusal keeps the draft; only another edit or blur retries it. */
  const refuse = async (thrown: Error) => {
    cycle.send({ kind: outcomeOf(thrown) === "unknown" ? "unknown" : "refused" });

    if (!(thrown instanceof RpcError && thrown.code === -32003)) throw thrown;

    saveAfterPause.clear();
    cycle.send({ kind: "external", actor: "unknown", version: cycle.next() });
    await list.reload();

    const failure = list.failure();

    if (failure) throw new Error(failure);
  };

  /** `mine`: the user chose Keep mine, so the write replaces whatever the Pad now holds. `save`: the cycle the caller just moved, which `cycle.save` shows only once that settles. */
  const write = (mine = false, save = cycle.save()) =>
    act(async () => {
      const resolveConflict = mine || (save.kind === "dirty" && save.due === "keep-mine");

      if (save.kind === "dirty" ? save.due === null : !(save.kind === "conflict" && mine)) return;

      const version = save.kind === "conflict" ? save.version : cycle.version();
      const expectedRevision = resolveConflict ? pad().revision : sourceRevision;
      const text = finalDraft === undefined ? currentDraft() : finalDraft;

      if (text === null) {
        cycle.send({ kind: "skipped" });
        const message = copy.padSourceMappingFailed;

        if (closed) props.onLateFailure(message);
        else actionFailure.show(message, "source-mapping");

        return;
      }

      if (text === origin() && !resolveConflict) {
        cycle.send({ kind: "skipped" });

        return;
      }

      capture();

      if (cycle.send({ kind: "send", text, version, mine: resolveConflict }).kind !== "sending") return;

      const sent = await field.send(() => applying(() => written(sharing, `pad:${destination.object}`, text, "pad.write", params => connected.app.rpc("pad.write", params), { name, text, expectedRevision, expectedIncarnation: destination.object })));

      if (sent.kind === "skipped") {
        cycle.send({ kind: "refused" });

        return;
      }

      if (sent.kind === "unknown") {
        cycle.send({ kind: "unknown" });
        actionFailure.show(copy.draftStatus.unknown);

        return;
      }

      if (sent.kind === "refused") return refuse(sent.error);

      const next = sent.result;
      const before = cycle.save();
      cycle.send({ kind: "applied", version, current: currentDraft() === next.text });
      actionFailure.clear();
      props.onFailureCleared?.();

      // A newer explicit choice owns its baseline; an older reply cannot undo it.
      if (before.kind === "sending" && before.version === version) adopt(next);
      else if (before.kind === "sending") {
        // An external change during the write still needs an explicit choice.
        sourceRevision = next.revision;
        setOrigin(next.text);
      }

      // The cycle, the origin and the shown text the reply just moved are read below, by this and by the next `write`.
      commitWrites();
      props.onAcknowledged?.(destination.object, next);

      // A write asked for in flight goes out now; with none due, `write` sends nothing.
      void write();
    });

  const save = async () => {
    saveAfterPause.clear();
    await write(false, cycle.send({ kind: "due", due: "autosave" }));
  };

  // PW11, PW13: a Pad with text and no kept draft opens as its walk; a new, empty or kept-draft Pad opens in Edit. PW12: Done shows the walk only once the editor's text is saved.
  const { reading, walkAt, edit, done, finish, editFocus, mount } = createPadReading({
    kept: () => Boolean(recovered) || invalid(), text: opened.text, name, origin, initialFocus: props.initialFocus, editor: () => editor, act,
    save, saved: () => cycle.save().kind === "clean" && actionFailure.message() === null, release: () => { editor = undefined; },
  }, () => props.surface.close("key"));

  const exportToFile = () => act(() => exportPad(connected.app, name)); const holdBody = holdingPlace(host => host.querySelector(".pad-editor"));

  const remove = (source: ActivationSource) =>
    act(async () => {
      const focus = captureFocus();
      const close = document.activeElement?.closest(".drawer, .pad-centre")?.querySelector<HTMLElement>(".close, .pad-spine");
      saveAfterPause.clear();
      cycle.send({ kind: "skipped" });
      const failures = await connected.drafts.undo.removePads([{ name, incarnation: destination.object }], `pad:${destination.object}`);

      if (failures.length) throw new Error(failures[0]!.message);
      cycle.send({ kind: "gone", byMe: true });
      actionFailure.clear();
      props.onFailureCleared?.();
      await list.reload();
      // A deletion event can remove the focused Delete button before its reply closes the Drawer.
      focus(() => { if (document.activeElement === document.body) close?.focus({ preventScroll: true }); });
      props.surface.close(source);
      queueMicrotask(() => connected.drafts.undo.handoff(`pad:${destination.object}`, historyRegion(document.activeElement)));
      await keepRegionFocus(list.reload, ".pad-name");
    });

  const onChange = () => {
    setEditing(true);
    setSelected(editor?.selectedText() ?? "");
    const edited = cycle.send({ kind: "edited" });

    if (edited.kind !== "sending" && editor?.unchanged()) {
      capture(true);
      settle(pad());

      return;
    }

    capture(true);

    if (["dirty", "sending"].includes(edited.kind)) saveAfterPause();
  };

  const onText = (text: string) => {
    setShown(text);
    capture();
  };

  const onEditorBlur = (next: EventTarget | null) => {
    if (next instanceof Element && next.closest(".pad-rich-editor, [data-dismiss-failure]")) return;

    void save();
  };

  const keepMine = () => {
    if (cycle.save().kind !== "sending" && ownDrafts().some(draft => draft.status === "unknown" || draft.status === "pending")) {
      void resume();

      return;
    }

    field.save();
    saveAfterPause.clear();
    void write(true, cycle.send({ kind: "due", due: "keep-mine" }));
  };

  const resume = () => act(async () => {
    const pending = ownDrafts().filter(draft => draft.status === "pending" || draft.status === "unknown");

    if (pending.length) {
      const current = await connected.app.rpc("pad.read", { name });

      if (current.incarnation !== destination.object) {
        cycle.send({ kind: "gone", byMe: false });

        return;
      }

      // pad.read identifies the original but cannot acknowledge a particular write.
      // Even identical current bytes could be another writer's; retain unknown snapshots.
      actionFailure.show(copy.draftStatus.unknown);

      return;
    }

    field.save();
    cycle.send({ kind: "resume" });
    void save();
  });

  const useTheirs = () => {
    // The draft goes first: settling the editor must not keep a new one for discard to take.
    const discarded = field.discard();
    setInvalid(false); settle(pad());

    return discarded;
  };

  // U7310d: the Pad's failures and conflicts show as toasts.
  createMessageToast({ started: true,
    get message() { return actionFailure.message() ?? note.message(); }, dismiss: () => { if (actionFailure.message()) { actionFailure.clear(); props.onFailureCleared?.(); } else note.dismiss(); },
    get recover() { return retentionProblem() ? { run: () => connected.drafts.retry(), label: copy.storageRetry } : undefined; },
    get action() { return <>
        <Show when={retentionProblem()}>
          <CopyButton app={connected.app} text={invalid() ? JSON.stringify(retained?.value) : currentDraft() ?? shown()} onSuccess={() => actionFailure.clear()} onFailure={error => actionFailure.show(copy.copyDraftFailure(String(error)))}>{sourceLabel}</CopyButton>
          <BusyButton kind="quiet" busyLabel={copy.discarding} onClick={useTheirs}>{copy.discardRevision}</BusyButton>
        </Show>
        <Show when={actionFailure.kind() === "source-mapping"}><CopyButton app={connected.app} text={editor?.snapshot().text ?? shown()} onSuccess={() => actionFailure.clear()} onFailure={error => actionFailure.show(copy.copyDraftFailure(String(error)))}>{copy.copyMyText}</CopyButton></Show>
        <Show when={awaitingResume() && !retentionProblem()}><BusyButton kind="primary" disabled={resumeBlocked()} busyLabel={copy.resuming} onClick={() => resume()}>{copy.resume}</BusyButton></Show>
        <Show when={conflictActor()}><button data-button="quiet" type="button" class="word" onClick={() => keepMine()}>{copy.keepMine}</button><BusyButton kind="quiet" class="word" busyLabel={copy.discarding} onClick={useTheirs}>{copy.useTheirs}</BusyButton></Show>
      </>; } });

  const head = () => (
    <PadHead
      reading={reading()} deleted={deleted()} changes={changes}
      deleteBlocked={connected.drafts.undo.pending() || connected.drafts.undo.uncertain()}
      onExport={() => void exportToFile()} onDelete={() => { actionFailure.clear(); void remove("key"); }} onEdit={edit} onDone={() => done()} above={props.above} below={props.below}
      keep={<Show when={!deleted()}><PadKeep name={name} home={props.initial.home} kept={props.initial.kept ?? false} onFailure={message => actionFailure.show(message)} /></Show>}
      heading={<Show when={reading()} fallback={<PadTitle name={name} incarnation={destination.object} onRenamed={props.surface.reopen} locked={deleted()} reload={list.reload} returnFocus={() => editor?.focus()} fail={message => { if (message === null) actionFailure.clear(); else actionFailure.show(message); }} />}><PadReadName name={name} /></Show>}
    />
  );

  return (
    <div class="pad-body" ref={holdBody} data-pad-width={maximised() ? width() : undefined} data-history-region={`pad:${destination.object}`}>
      {head()}
      <SharedLines actor={pad().creator} key={`pad:${destination.object}`} />
      <PadChangesView changes={changes}><Show when={!reading()} fallback={<Walk home={props.initial.home} name={name} text={origin()} storage={walkStorage(connected.project.path)} reducedMotion={connected.reducedMotion} heading={props.heading} at={walkAt()} onEdit={edit} onFinish={finish} />}><Loading>
        <PadRichEditor source={{ name, home: props.initial.home, pad: true, picks: pad().picks }}
          toolbar={<Show when={maximised()}><SegmentGroup label={copy.padWidth} segments={copy.padWidths} value={width()} onValueChange={setWidth} /></Show>}
          initialFocus={editFocus()}
          text={source}
          readonly={invalid()}
          onChange={onChange}
          onText={onText}
          onBlur={onEditorBlur}
          onSelection={() => { capture(); setSelected(editor?.selectedText() ?? ""); }}
          onReady={(ready) => {
            editor = ready;
            adoptEditor(ready, { first: mount.first, heading: mount.first ? props.heading : undefined, editing: editing(), text: origin(), draft, recovered }, () => { setInvalid(true); actionFailure.show(copy.draftRetention(connected.project.name, copy.pad, "invalid")); });
          }}
        />
      </Loading></Show></PadChangesView>
      <PadNotes name={name} revision={() => originalRevision} selection={selected} restoreFocus={() => editor?.focus()} />
    </div>
  );
};

/** Body of a Pad's Drawer: the Pad is read once, as the user's Touch. */
export const PadDrawer = (props: {
  name: string;
  heading?: string | undefined;
  pads: Accessor<readonly PadRow[]>;
  onLateFailure: (message: string) => void;
  onFailureCleared?: (() => void) | undefined;
  /** Successful pad.write reply for the captured original incarnation, even after closure; never an event echo or read recovery. */
  onAcknowledged?: ((incarnation: Pad["incarnation"], saved: Pad) => void) | undefined;
  above?: JSX.Element; below?: JSX.Element;
  surface?: Surface;
}) => {
  const connected = useConnectedProject();
  const initialFocus = captureFocus();

  const surface = untrack(() => props.surface) ?? {
    close: (source: ActivationSource) => connected.drawer.close(source), reopen: (name: string) => connected.drawer.open(() => <PadDrawer name={name} pads={props.pads} onLateFailure={props.onLateFailure} onFailureCleared={props.onFailureCleared} onAcknowledged={props.onAcknowledged} />, "key", { kind: "pad", project: connected.project.path }) };

  // U7499b: the Pad is read when the Drawer opens on it and when it leaves it, and it keeps its place on the Pads tab meanwhile.
  const padRead = usePadRead();
  const list = usePadList();
  const seen = () => untrack(() => list.pads().find(pad => pad.name === props.name));

  createEffect(() => props.name, name => {
    padRead.setOpen(name);

    return () => {
      const left = seen();

      if (left) padRead.record(left);

      if (untrack(padRead.open) === name) padRead.setOpen(null);
    };
  });

  return (
    <OpenItem
      item={`pad:${props.name}`}
      read={() => connected.app.rpc("pad.read", { name: props.name }).then(pad => { padRead.record(pad);

 return pad; })}
    >
      {pad => (
        <PadBody
          initialFocus={initialFocus}
          initial={pad}
          pads={props.pads}
          heading={props.heading}
          onLateFailure={props.onLateFailure}
          onFailureCleared={props.onFailureCleared}
          onAcknowledged={(incarnation, saved) => {
            // U7499b: a save is the user's own write, so it counts as read.
            padRead.record(saved);
            props.onAcknowledged?.(incarnation, saved);
          }}
          above={props.above} below={props.below} surface={surface}
        />
      )}
    </OpenItem>
  );
};

/** The Pad's Drawer over the shared list; a late failure is the caller's to show. */
export const PadHost = (props: { name: string; heading?: string | undefined; onLateFailure?: (message: string) => void }) => (
  <PadDrawer name={props.name} heading={props.heading} pads={usePadList().pads} onLateFailure={props.onLateFailure ?? (() => {})} />
);
