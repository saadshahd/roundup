import { copy } from "./copy";
import { createUpdateOffer, type UpdateOffer } from "./updateOffer";
import { createEffect, createMemo, createSignal, For, getOwner, onCleanup, runWithOwner, Show, untrack } from "solid-js";
import { render } from "@solidjs/web";
import type { VirtualizedFileDiff } from "@pierre/diffs";
import type { FileComparison } from "@contracts/agent/FileComparison";
import type { LineSpan } from "@contracts/agent/LineSpan";
import type { CompareTarget } from "@contracts/agent/CompareTarget";
import type { CompareFileParams } from "@contracts/agent/CompareFileParams";
import type { OwnedGroupKey } from "@contracts/agent/OwnedGroupKey";
import { appIsDark } from "../settings/preferences";
import { useConnectedProject } from "../state/connectedProject";
import { PaneLine } from "./PaneLine";
import { failureOf } from "../app/failureOf";
import { fileReadWhy, type FileWhy } from "../app/refusalCopy";
import { groupsOf } from "./owned";
import { reply } from "./notes";
import { changeAt, changeStarts, placeOf, revealerOf, sideName } from "./lines";
import type { ChangeStart, LineSelection, Places } from "./lines";
import { isLine, notable } from "./notes";
import type { LineNote, Notes } from "./notes";
import type { CompareRecord } from "@contracts/agent/CompareRecord";
import { compareParams, firstLine, hiddenKind, noticeFor, revisionOf, sameRead, sameRevisions, unshownWhy } from "./fileState";
import { annotate, drawDiff, gatheredNotes, lineAnnotations, renderedApart } from "./diffDraw";
import { outdated } from "./diffDraw";
import { isMark } from "./diffDraw";
import type { Annotated, Composer, Shared, Stamped } from "./diffDraw";
import { LineMark } from "./LineMark";
import { SelectionBar, createBarOwner } from "./SelectionBar";
import { createSpotted, undrawn } from "./spots";
import { SpotList } from "./SpotLine";
import type { Spot } from "@contracts/agent/Spot";
import { createLate } from "./late";
import { NoteForm } from "./NoteForm";
import { NoteView, acceptedAs } from "./NoteView";
import { NoteBatch, type DiffTarget } from "./NoteBatch";
import { ImagePane } from "./ImagePane";
import { drawsLines, imageHidden, imageSides } from "./images";

const scrollTo = (mount: HTMLElement, top: number) => {
  const scroller = mount.closest<HTMLElement>(".module-scroll");

  if (scroller) scroller.scrollTop = mount.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop + top; else mount.scrollTop = top;
};

export type Entered = "moved" | "none" | "wait";

export type DiffKeys = { focus: () => void; step: (direction: 1 | -1) => boolean; enter: (direction: 1 | -1) => Entered; reload: () => void; reveal: () => void; note: () => void; edit: () => void; remove: () => void; at: () => { path: string; side: "old" | "new"; line: number }; outdated: (note: LineNote) => boolean; read: () => FileComparison | undefined };

type Slot = { element: HTMLElement; metadata: Annotated; dispose: () => void };

const createSlots = () => {
  const slots = new Set<Slot>();

  const sweep = (drawn: ReadonlySet<Annotated> | undefined) => {
    for (const slot of slots) if (!drawn || !slot.element.isConnected || !drawn.has(slot.metadata)) { slot.dispose(); slot.element.parentElement?.remove(); slots.delete(slot); }
  };

  return { slots, sweep };
};

const Unshown = (props: { id: string; notes: Notes; gathered: readonly LineNote[]; read: FileComparison | undefined; spots: readonly Spot[]; drawable: boolean }) => <><Show when={props.gathered.length}><ul class="note-group" aria-label={copy.notesNoLongerShown}>
  <For each={props.gathered}>{note => <li><Show when={outdated(note, props.read)} fallback={<><p>{copy.selectedLines(note.side, copy.lineSpan(note.start, note.end), note.start === note.end)}{copy.originalContext}</p><p class="note-text">{note.text}</p></>}><NoteView note={note} status="outdated" edit={() => {}} remove={() => void props.notes.remove(props.id, note.id)} /></Show></li>}</For>
</ul></Show><SpotList spots={undrawn(props.spots, props.read, props.drawable)} /></>;

const drawableOf = (value: FileComparison | undefined, hidden: ReturnType<typeof hiddenKind>) => value !== undefined && drawsLines(value) && value.status !== null && hidden === null;

const createChangeCursor = () => {
  let starts: ChangeStart[] = [];
  let at = -1;

  return {
    set: (next: ChangeStart[], selection: LineSelection) => { starts = next; at = changeAt(starts, selection); },
    place: (selection: LineSelection) => { at = changeAt(starts, selection); },
    step: (direction: 1 | -1) => {
      const next = starts[at + direction];

      if (next) at += direction;

      return next;
    },
    within: (side: "old" | "new", span: LineSpan) => starts.find(each => span.start <= each.at[side] && each.at[side] <= span.end),
    enter: (direction: 1 | -1) => {
      at = direction === 1 ? 0 : starts.length - 1;

      return starts[at];
    },
  };
};

type Draft = { comparison: FileComparison; selection: LineSelection; editing?: LineNote };

const createNoteField = (props: { editing?: LineNote | undefined; record?: CompareRecord | undefined; onEdited: () => void }, read: () => FileComparison | undefined, refocus: () => void) => {
  const [form, setForm] = createSignal<Draft>();

  const ownNote = (note: LineNote) => {
    if (!props.record) return true;

    const value = untrack(read);

    return value !== undefined && sameRevisions(note.comparison, value);
  };

  const edit = (note: LineNote | undefined) => { if (note && note.sent === undefined && ownNote(note)) setForm({ comparison: note.comparison, selection: note, editing: note }); };

  createEffect(() => props.editing, edit);

  const open = (range: LineSelection) => {
    const value = read();

    if (value && value.status !== null && notable(value)) setForm({ comparison: value, selection: range });
  };

  const composer = createMemo((): Composer | undefined => {
    const draft = form();

    return draft && { composing: true, side: draft.selection.side, start: draft.selection.start, end: draft.selection.end, replacing: draft.editing?.id };
  });

  return { form, edit, open, composer, close: () => { setForm(undefined); props.onEdited(); refocus(); } };
};

type ReadProps = { waiting?: boolean | undefined; id: string; path: string; blob?: string | null | undefined; to?: CompareTarget | undefined; group?: OwnedGroupKey | undefined; record?: CompareRecord | undefined; from?: string | undefined; name?: string | undefined };

const createComparisonRead = (props: ReadProps) => {
  const { app, worktrees, owned } = useConnectedProject();
  const [read, setRead] = createSignal<FileComparison>();
  const [failure, setFailure] = createSignal<string | null>(null);
  const [why, setWhy] = createSignal<FileWhy | null>(null);
  const [loading, setLoading] = createSignal(true);
  const [painted, setPainted] = createSignal<{ path: string; blob: string | null }>(untrack(() => ({ path: props.path, blob: props.blob ?? null })));
  let displayed: { id: string; path: string } | undefined;
  let stopLoading = () => {};

  const updated = () => !loading() && painted().path === props.path && painted().blob !== (props.blob ?? null);

  let redraw = false;

  const load = (params: CompareFileParams) => {
    if (untrack(() => props.waiting)) return;
    stopLoading();
    setLoading(true);
    setPainted({ path: params.path, blob: untrack(() => props.blob) ?? null });
    const target = { id: params.id, path: params.path };
    let current = true;
    let cause = "";
    void reply(() => app.rpc("agent.compareFile", params).catch((refusal: Error) => { cause = refusal.message; throw refusal; })).then(result => {
      if (!current) return;

      setLoading(false);

      if (result.kind === "ok") {
        const same = displayed?.id === target.id && displayed.path === target.path;

        displayed = target;
        const again = redraw;

        redraw = false;
        setRead(previous => same && !again && previous && sameRead(previous, result.value) ? previous : result.value);
        setFailure(null);
      }
      else {
        setWhy(fileReadWhy(cause, copy.folderGone(untrack(() => props.name) ?? "")));
        setFailure(result.text);
      }
    });

    stopLoading = () => { current = false; };
  };

  const waiting = createMemo(() => props.waiting === true);

  const from = createMemo(() => props.from);

  const params = () => compareParams(props.id, props.path, props.to ?? "tree", props.group, from(), props.record);

  const worktree = createMemo(() => worktrees.read(props.id));

  createEffect(() => [worktree(), params(), waiting()] as const, ([, next]) => {
    const now = untrack(() => ({ blob: props.blob ?? null, painted: painted() }));

    if (now.painted.path === next.path && now.blob !== null && now.blob !== now.painted.blob) return;
    load(next);
  });
  onCleanup(() => stopLoading());

  const line = () => failure() === null ? unshownWhy(read()) : why() ?? { words: copy.fileUnread, retry: true };

  const retry = async () => {
    if (props.group === undefined || props.record !== undefined) return load(params());
    stopLoading();
    setLoading(true);
    const next = await owned.refresh(props.id) ?? owned.read(props.id);
    const found = groupsOf(next).find(group => group.files.some(file => file.path === props.path));
    const entry = found?.files.find(file => file.path === props.path);

    if (!found) {
      setLoading(false);
      const missing = fileReadWhy("file_missing", "");

      setWhy(missing);
      setFailure(missing?.words ?? "");

      return;
    }

    load(compareParams(props.id, props.path, props.to ?? "tree", { repo: found.repo, branch: found.branch, checkout: found.checkout, base_commit: found.base_commit }, entry?.from));
  };

  return { read, failure, line, setFailure, loading, updated, retry, reread: () => { redraw = true; load(params()); } };
};

export const DiffReader = (props: { waiting?: boolean | undefined; shared?: Shared | undefined; updates?: UpdateOffer | undefined; batch?: boolean | undefined; onFocus?: (() => void) | undefined; onDrawn?: (() => void) | undefined; id: string; name: string; path: string; from?: string | undefined; blob?: string | null | undefined; places?: Places | undefined; keys?: ((keys: DiffKeys) => void) | undefined; target?: DiffTarget | undefined; arrived?: (() => void) | undefined; spots?: readonly Spot[] | undefined; openAt?: ((path: string, at: { side: "new"; line: number }) => void) | undefined; to?: CompareTarget | undefined; group?: OwnedGroupKey | undefined; record?: CompareRecord | undefined; notes: Notes; editing?: LineNote | undefined; onEdited: () => void; recover: () => void }) => {
  const [selection, setSelection] = createSignal<LineSelection>({ side: "new", start: 1, end: 1 });
  const [focused, setFocused] = createSignal(false, { ownedWrite: true });
  const [placed, setPlaced] = createSignal(false);
  const owner = getOwner();

  const { read, failure, line, setFailure, loading, updated, retry, reread } = createComparisonRead(props);
  const { form, edit, open: openNote, composer, close: closeForm } = createNoteField(props, read, () => focusHost());
  const [renderer, setRenderer] = createSignal<VirtualizedFileDiff<Annotated>>();
  const [coarse, setCoarse] = createSignal(false); const dark = appIsDark();
  const [host, setHost] = createSignal<HTMLDivElement>();
  const [shown, setShown] = createSignal<{ path: string; kind: "whitespace" | "large" }>();
  const changes = createChangeCursor();
  let rendered: { path: string; revision: string } | undefined;
  let focusHost = () => {};

  let revealNearest = () => {}, moveTo = (_side: "old" | "new", _line: number) => {};

  const hidden = createMemo(() => hiddenKind(read(), shown()?.path === props.path ? shown()?.kind : undefined));

  const undrawnYet = () => failure() === null && !props.waiting && (read() === undefined ? loading() : drawableOf(read(), hidden()) && renderer() === undefined);

  const slow = createLate(() => undrawnYet() ? props.path : undefined);

  const notice = createMemo(() => noticeFor({ value: read(), hidden: hidden(), loading: loading(), slow: slow(), failed: failure() !== null, coarse: coarse(), path: props.path }));

  const notes = createMemo(() => props.notes.all(props.id).filter(isLine));

  const { slots, sweep } = createSlots();

  const spotted = createSpotted(() => props.spots);

  const bar = createBarOwner();

  onCleanup(() => sweep(undefined));

  const annotation = (metadata: Annotated) => {
    const element = document.createElement("div");
    const draft = untrack(form);

    const content = () => {

      if (isMark(metadata)) return <LineMark metadata={metadata} id={props.id} to={props.to ?? "tree"} openAt={props.openAt} />;

      if ("composing" in metadata) return draft ? <NoteForm id={props.id} comparison={draft.comparison} notes={props.notes} selection={draft.selection} editing={draft.editing} close={closeForm} focus={setFocused} /> : undefined;

      return <NoteView note={metadata} status={metadata.sent !== undefined ? acceptedAs(metadata) : props.notes.noteState(props.id, metadata)} edit={() => edit(metadata)} remove={() => void props.notes.remove(props.id, metadata.id)} />;
    };

    slots.add({ element, metadata, dispose: runWithOwner(owner, () => render(content, element, undefined, { owner })) ?? (() => {}) });

    return element;
  };

  let stamp = (_stamped: Partial<Stamped>) => {};

  createEffect(() => ({ view: renderer(), lines: lineAnnotations(read(), notes(), composer(), spotted(), props.record !== undefined), active: focused() }), ({ view, lines, active }) => {
    if (!view) return;
    annotate(view, lines, untrack(placed) ? untrack(selection) : undefined);
    sweep(new Set(lines.map(line => line.metadata)));
    stamp({ noted: lines.flatMap(({ metadata }) => isMark(metadata) ? [] : [{ side: metadata.side, start: metadata.start, end: metadata.end, focused: "composing" in metadata && active }]) });
  });

  createEffect(() => ({ view: renderer(), spot: spotted().map(({ start, end }) => ({ start, end })) }), ({ view, ...spans }) => { if (view) stamp(spans); });

  createEffect(() => !loading() && !drawableOf(read(), hidden()), settled => { if (settled) props.onDrawn?.(); });

  createEffect(() => {
    const value = read();
    const mount = host();

    if (!value || !mount || !drawableOf(value, hidden())) return undefined;

    return { value, mount, dark: dark() };
  }, target => {
    if (!target) return;
    const { value, mount, dark } = target;
    const { shared, onFocus } = props;
    let current = true;
    let dispose: (() => void) | undefined;
    void failureOf(async () => {
      const drawn = await drawDiff(value, mount, { current: () => current, shared, selection, pick: range => { setPlaced(true); setSelection(range); bar.show(); changes.place(range); onFocus?.(); remember(); }, note: range => openNote(range), annotation, dark });

      if (!drawn) return;
      const { view, virtualizer, container, fileDiff, coarse } = drawn;

      stamp = drawn.stamp;

      setCoarse(coarse);

      const revision = revisionOf(value);
      const place = placeOf(props.places, value.newPath, revision, firstLine(value));

      const kept = props.places?.get(value.newPath);
      const restarted = shared !== undefined && kept !== undefined && kept.revision !== revision;

      changes.set(changeStarts(fileDiff), place.selection);
      rendered = { path: value.newPath, revision };
      setSelection(place.selection);
      setPlaced(kept !== undefined);

      if (!shared) virtualizer.setup(mount);

      if (!await renderedApart(drawn, shared, () => current)) return;

      setRenderer(view);

      if (kept !== undefined) view.setSelectedLines({ side: sideName(selection().side), start: selection().start, end: selection().end });
      queueMicrotask(() => props.onDrawn?.());

      if (!shared) mount.scrollTop = place.scroll;

      if (restarted && shared?.scroller) shared.scroller.scrollTop = mount.closest<HTMLElement>(".module-file")?.offsetTop ?? 0;

      moveTo = (side, line) => {
        setPlaced(true);
        setSelection({ side, start: line, end: line });
        view.setSelectedLines({ side: sideName(side), start: line, end: line });
        const position = view.getLinePosition(line, sideName(side));

        if (position) scrollTo(mount, position.top);
        bar.show(); onFocus?.();
        remember();
      };

      focusHost = () => { mount.tabIndex = -1; mount.focus(); };

      revealNearest = revealerOf(view, fileDiff, selection);

      // listener-owner: removed with the rendered diff in the dispose below.
      if (!shared) mount.addEventListener("scroll", remember);
      dispose = () => {
        remember();
        mount.removeEventListener("scroll", remember);
        rendered = undefined;
        moveTo = () => {};

        focusHost = () => {};

        revealNearest = () => {};

        stamp = () => {};

        setRenderer(undefined); view.cleanUp();

        if (!shared) virtualizer.cleanUp();
        container.remove();
      };
    }).then(error => { if (current && error) setFailure(error); });

    return () => { current = false; dispose?.(); };
  });

  const remember = () => {
    const mount = host();

    if (rendered !== undefined && mount && placed()) props.places?.set(rendered.path, { revision: rendered.revision, scroll: props.shared ? 0 : mount.scrollTop, selection: selection() });
  };

  createEffect(() => ({ view: renderer(), target: props.target }), ({ view, target }) => {
    if (!view || !target || rendered?.path !== target.path) return;
    const change = target.span && changes.within(target.side, target.span);

    queueMicrotask(() => { moveTo(change?.side ?? target.side, change ? change.at[change.side] : target.line); focusHost(); });
    props.arrived?.();
  });

  createEffect(() => props.keys, keys => keys?.({
    at: () => ({ path: props.path, side: selection().side, line: selection().start }), outdated: note => outdated(note, read(), props.record !== undefined), read: () => read(),
    focus: () => focusHost(), reload: () => reload(), reveal: () => revealNearest(), note: () => openNote(selection()), edit: () => edit(noteOnLine()),
    remove: () => { const note = noteOnLine();

      if (note) void props.notes.remove(props.id, note.id);
    },
    step: direction => {
      const next = changes.step(direction);

      if (!next) return false;
      moveTo(next.side, next.at[next.side]);

      return true;
    },
    enter: direction => {
      const next = changes.enter(direction);

      if (next) moveTo(next.side, next.at[next.side]);

      return next ? "moved" : loading() || props.waiting || (drawableOf(read(), hidden()) && rendered === undefined) ? "wait" : "none";
    },
  }));

  const gathered = createMemo(() => gatheredNotes(read(), notes(), props.record !== undefined));

  const noteOnLine = () => {
    const at = selection();

    return notes().find(note => note.side === at.side && note.start <= at.start && at.start <= note.end && note.comparison.newPath === props.path);
  };

  const reload = () => { setShown(undefined); reread(); };

  const updateKey = () => `${props.path}:${props.blob}`;

  (untrack(() => props.updates) ?? createUpdateOffer(() => props.name)).add({ key: updateKey, active: updated, reload });

  return <section class="diff-reader" aria-label={props.waiting ? undefined : copy.diff} data-waiting={props.waiting || undefined} onKeyDown={event => { if (event.key === "Escape" && bar.shown()) { bar.hide(); event.preventDefault(); } }}>
    <PaneLine text={line()?.words ?? (props.waiting ? null : notice())} action={line()?.retry ? { label: copy.retry, icon: "rotate-cw", busy: loading(), run: () => void retry() } : hidden() === "whitespace" || hidden() === "large" ? { label: hidden() === "large" ? copy.showAnyway : copy.showWhitespace, icon: "down", run: () => setShown({ path: props.path, kind: hidden() === "large" ? "large" : "whitespace" }) } : undefined} /><Show when={props.waiting}><div class="diff-waiting" /></Show> <SelectionBar open={bar.shown() && renderer() !== undefined} host={host()} note={() => openNote(selection())} dismiss={bar.hide} />
    <Show when={read()}>{value => <Show when={value().status !== null && drawsLines(value())}><div class="diff-content" tabindex="-1" ref={setHost} /></Show>}</Show>
    <Show when={read()}>{value => <Show when={value().status !== null && imageHidden(value()) === null ? imageSides(value()) : null} keyed>{sides => <ImagePane sides={sides} />}</Show>}</Show>
    <Unshown id={props.id} notes={props.notes} gathered={gathered()} read={read()} spots={props.spots ?? []} drawable={drawableOf(read(), hidden())} />
    <Show when={props.batch !== false}><NoteBatch fallback={() => focusHost()} recover={props.recover} id={props.id} name={props.name} notes={props.notes} comparison={read()} edit={note => { if (isLine(note)) edit(note); }} /></Show>
  </section>;
};
