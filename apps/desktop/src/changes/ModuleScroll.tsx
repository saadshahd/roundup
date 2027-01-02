import { createEffect, createMemo, createSignal, For, onCleanup, onSettled, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import type { ChangePart } from "@contracts/agent/ChangePart";
import type { CompareTarget } from "@contracts/agent/CompareTarget";
import type { OwnedGroupKey } from "@contracts/agent/OwnedGroupKey";
import { DiffReader } from "./DiffReader";
import { createUpdateOffer } from "./updateOffer";
import type { DiffKeys } from "./DiffReader";
import type { Shared } from "./diffDraw";
import type { Places } from "./lines";
import type { Spot } from "@contracts/agent/Spot";
import { NoteBatch, type DiffTarget } from "./NoteBatch";
import { isItem } from "./notes";
import type { Item, ItemNote, LineNote, Notes } from "./notes";
import { copy } from "./copy";
import { queueFocus } from "../keys/focus";
import { Icon } from "../ink/Icon";
import { ItemNotes } from "./ItemNoteForm";
import type { Composing } from "./ItemNoteForm";
import type { ItemTarget } from "./itemNotes";
import { Counts, PathWords } from "./ChangedTree";
import { fullName } from "./names";
import { statusText } from "./paths";
import type { AgentFolds } from "./folds";

const createComposer = (fallback: () => void) => {
  const [form, setForm] = createSignal<Composing>();
  let opener: Element | null = null;

  const compose = (next: Composing | undefined, from: Element | null = document.activeElement) => {
    if (next) opener = from;
    setForm(next);

    if (!next) queueFocus(() => { if (opener instanceof HTMLElement && opener.isConnected) opener.focus(); else fallback(); });
  };

  return { form, compose };
};

export type ScrollKeys = DiffKeys & { noteItem: (item: Pick<Item, "kind" | "name">, from?: Element) => void; page: (direction: 1 | -1) => boolean };

const READ_AHEAD = 4000;

const watching = (root: HTMLElement | undefined, sections: Map<string, HTMLElement>, report: (path: string) => void) => {
  if (typeof IntersectionObserver === "undefined" || !root) return undefined;

  const observer = new IntersectionObserver(entries => {
    for (const entry of entries) if (entry.isIntersecting && entry.target instanceof HTMLElement && entry.target.dataset.path !== undefined) report(entry.target.dataset.path);
  }, { root, rootMargin: `${READ_AHEAD}px 0px` });

  for (const element of sections.values()) observer.observe(element);

  return observer;
};

type Line = { side: "old" | "new"; line: number };

const statusWord = (file: ChangedFile) => file.status === "renamed" && file.from != null ? copy.renamedFrom(file.from) : file.status === "modified" ? undefined : statusText[file.status];

const FileLine = (props: { file: ChangedFile; folded: boolean; changed: boolean; toggle: () => void }) => <button type="button" class="file-line" aria-label={copy.fileLine(props.file.path)} aria-expanded={props.folded ? "false" : "true"} onClick={() => props.toggle()}>
  <span class="file-line-chevron"><Icon name={props.folded ? "right" : "down"} /></span>
  <PathWords path={fullName(props.file.path)} />
  <Show when={statusWord(props.file)}>{word => <span class="file-line-status">{word()}</span>}</Show>
  <Show when={props.file.counts}>{counts => <Counts added={counts().added} removed={counts().removed} />}</Show>
  <Show when={props.changed}><span class="file-line-mark" role="img" aria-label={copy.changedSinceFolded} /></Show>
</button>;

const createHold = (scroller: () => HTMLElement | undefined, sections: ReadonlyMap<string, HTMLElement>) => {
  let anchor: { element: HTMLElement; top: number } | undefined;
  let own = false;

  const take = () => {
    const root = scroller();

    if (!root) return;
    const edge = root.getBoundingClientRect().top;
    const element = [...sections.values()].find(each => each.getBoundingClientRect().bottom > edge);

    anchor = element && { element, top: element.getBoundingClientRect().top - edge };
  };

  const hold = () => {
    const root = scroller();

    if (!root || !anchor?.element.isConnected) return take();
    const delta = anchor.element.getBoundingClientRect().top - root.getBoundingClientRect().top - anchor.top;

    if (Math.abs(delta) < 1) return;
    own = true;
    root.scrollTop += delta;
    requestAnimationFrame(() => { own = false; });
  };

  const scrolled = () => {
    if (!own) take();
  };

  const aim = (element: HTMLElement) => {
    anchor = { element, top: 0 };
    hold();
  };

  return { take, hold, scrolled, aim };
};

const paged = (scroller: HTMLDivElement | undefined, take: () => void, direction: 1 | -1) => {
  if (!scroller) return true;
  const room = scroller.scrollHeight - scroller.clientHeight;

  if (direction === 1 && scroller.scrollTop >= room - 1) return true;
  scroller.scrollTop = Math.min(Math.max(room, 0), Math.max(0, scroller.scrollTop + direction * scroller.clientHeight));
  take();

  return false;
};

type RecordReach = { repo: string; nameOf: (id: string) => string } | undefined;

const sliceOf = (record: RecordReach, part: ChangePart | undefined) => part && record ? { repo: record.repo, before: part.before, after: part.after } : undefined;

const slicesOf = (record: RecordReach, file: ChangedFile | undefined): readonly ChangePart[] => record ? file?.parts ?? [] : [];

const Parts = (props: { record: NonNullable<RecordReach>; file: ChangedFile | undefined; reader: (part: ChangePart, at: () => number) => JSX.Element }) => <For each={slicesOf(props.record, props.file)}>{(part, at) => <>
  <Show when={slicesOf(props.record, props.file).length > 1 ? part : undefined}>{each => <h3 class="module-part">{copy.partOf(each().agents.map((id: string) => props.record.nameOf(id)), each().checkout)}</h3>}</Show>
  {props.reader(part, at)}
</>}</For>;

const partsOf = (readers: Map<string, DiffKeys>) => {
  const partReaders = new Map<string, Set<DiffKeys>>();

  return {
    of: (path: string) => partReaders.get(path) ?? new Set<DiffKeys>(),
    clear: (path: string) => partReaders.delete(path),
    add: (path: string, api: DiffKeys, index: number) => {
      if (index === 0) readers.set(path, api);
      partReaders.set(path, (partReaders.get(path) ?? new Set()).add(api));

      onCleanup(() => {
        partReaders.get(path)?.delete(api);

        if (readers.get(path) === api) readers.delete(path);
      });
    },
  };
};

const expectedLines = (file: ChangedFile | undefined) => Math.min(40, 4 + (file?.counts ? file.counts.added + file.counts.removed : 8));

export const ModuleScroll = (props: { onCurrent: (path: string) => void; id: string; name: string; files: readonly ChangedFile[]; start: { path: string } | undefined; scroll: { get: () => number | undefined; set: (top: number) => void }; places: Places; keys: (keys: ScrollKeys) => void; item?: ItemTarget | undefined; itemOutdated: (note: ItemNote) => boolean; target: DiffTarget | undefined; arrived: () => void; onReady: () => void; to: CompareTarget; group?: OwnedGroupKey | undefined; record?: RecordReach; folds: AgentFolds; notes: Notes; recover: () => void; open: (path: string, at?: Line) => void; spots?: readonly Spot[] | undefined }) => {
  let scroller: HTMLDivElement | undefined;
  const sections = new Map<string, HTMLElement>();
  const readers = new Map<string, DiffKeys>();
  const parted = partsOf(readers);
  const [wanted, setWanted] = createSignal<ReadonlySet<string>>(new Set());
  const [editing, setEditing] = createSignal<LineNote>();
  const { form, compose } = createComposer(() => here()?.focus());

  const paths = createMemo(() => props.files.map(file => file.path));
  const byPath = createMemo(() => new Map(props.files.map(file => [file.path, file])));
  const fileOf = (path: string) => byPath().get(path);

  const foldedPath = (path: string) => {
    const file = fileOf(path);

    return file !== undefined && props.folds.folded(file);
  };

  let current = "";
  let seen: string | undefined;

  const see = () => {
    const root = scroller;

    if (!root) return;
    const edge = root.getBoundingClientRect().top + 1;
    const path = root.scrollTop + root.clientHeight >= root.scrollHeight - 1 && seen !== undefined && (sections.get(seen)?.getBoundingClientRect().top ?? 0) > edge ? seen : paths().find(each => (sections.get(each)?.getBoundingClientRect().bottom ?? 0) > edge);

    if (path === undefined || path === seen) return;
    seen = path;
    props.onCurrent(path);
  };

  let pending: { path: string; direction: 1 | -1 } | undefined;

  const want = (...list: (string | undefined)[]) => setWanted(before => {
    const next = new Set(before);

    for (const path of list) if (path !== undefined) next.add(path);

    return next.size === before.size ? before : next;
  });

  const reported = (path: string) => want(path, paths()[paths().indexOf(path) + 1]);

  let observer: IntersectionObserver | undefined;

  const watch = () => {
    observer = watching(scroller, sections, reported);
  };

  onCleanup(() => observer?.disconnect());

  const startPath = () => props.start?.path ?? paths()[0];

  const shared: Shared = { scroller: undefined };
  const updates = createUpdateOffer(() => props.name);
  const hold = createHold(() => scroller, sections);
  let resizing: ResizeObserver | undefined;

  onCleanup(() => resizing?.disconnect());

  onCleanup(() => shared.virtualizer?.cleanUp());

  onSettled(() => {
    watch();

    if (typeof ResizeObserver !== "undefined") {
      resizing = new ResizeObserver(hold.hold);

      for (const element of sections.values()) resizing.observe(element);
    }

    current = startPath() ?? "";

    want(current);

    if (foldedPath(current)) props.onReady();

    if (scroller) {
      const first = props.start?.path;

      const section = first === undefined ? undefined : sections.get(first);

      if (section) {
        seen = first;
        hold.aim(section);
      } else {
        scroller.scrollTop = props.scroll.get() ?? 0;
        hold.take();
      }

      see();
      const remember = () => { props.scroll.set(scroller?.scrollTop ?? 0); hold.scrolled(); see(); };

      // listener-owner: removed in the cleanup below with the scroll.
      scroller.addEventListener("scroll", remember);

      return () => scroller?.removeEventListener("scroll", remember);
    }

    return undefined;
  });

  createEffect(() => props.start, asked => {
    const start = asked?.path;
    const section = start === undefined ? undefined : sections.get(start);

    if (start === undefined || !section) return;
    current = start;
    seen = start;
    want(start);
    hold.aim(section);
  });

  const cross = (from: number, direction: 1 | -1) => {
    for (let at = from + direction; at >= 0 && at < paths().length; at += direction) {
      const path = paths()[at] ?? "";

      if (foldedPath(path)) continue;
      want(path);
      const result = readers.get(path)?.enter(direction) ?? "wait";

      if (result === "wait") { pending = { path, direction };

 return; }

      if (result === "moved") { current = path;

 return; }
    }
  };

  const resume = () => {
    if (!pending) return;
    const { path, direction } = pending;
    const result = readers.get(path)?.enter(direction) ?? "wait";

    if (result === "wait") return;
    pending = undefined;

    if (result === "moved") current = path; else cross(paths().indexOf(path), direction);
  };

  const here = () => readers.get(current);

  createEffect(() => paths().filter(foldedPath), folded => { for (const path of folded) { readers.delete(path); parted.clear(path); } });

  createEffect(() => props.keys, keys => keys({
    focus: () => here()?.focus(),
    step: direction => {
      pending = undefined;

      if (!here()?.step(direction)) cross(paths().indexOf(current), direction);

      return true;
    },
    enter: () => "none",
    page: direction => paged(scroller, hold.take, direction),
    reload: () => { for (const reader of readers.values()) reader.reload(); },
    reveal: () => here()?.reveal(),
    note: () => here()?.note(),
    edit: () => here()?.edit(),
    remove: () => here()?.remove(),
    at: () => here()?.at() ?? { path: current, side: "new", line: 1 },
    read: () => here()?.read(),
    outdated: note => [...parted.of(note.comparison.newPath)].some(reader => reader.outdated(note)),
    noteItem: (item, from) => compose({ item }, from),
  }));

  return <div class="module-pane">
    <Show when={props.item}>{item => <ItemNotes id={props.id} notes={props.notes} target={item()} form={form()} setForm={compose} outdated={props.itemOutdated} />}</Show>
    <div class="module-scroll" tabindex="-1" aria-label={props.name} ref={element => { scroller = element; shared.scroller = element; }}>
    <For each={paths()}>{path => {
      const spots = createMemo(() => (props.spots ?? []).filter(spot => spot.path === path), { equals: (a, b) => a.length === b.length && a.every((each, at) => each === b[at]) });

      const folded = () => foldedPath(path);
      const [drawn, setDrawn] = createSignal(false);

      let section: HTMLElement | undefined;

      onCleanup(() => {
        if (section) {
          observer?.unobserve(section);
          resizing?.unobserve(section);
        }

        sections.delete(path);
        readers.delete(path);
        parted.clear(path);
      });

      const reader = (part: ChangePart | undefined, at: () => number) => <DiffReader waiting={!wanted().has(path)} shared={shared} updates={updates} batch={false} id={props.id} name={props.name} path={path} from={fileOf(path)?.from} blob={part?.after ?? fileOf(path)?.blob} spots={spots()} openAt={props.open} places={props.places} to={props.to} group={props.group} record={sliceOf(props.record, part)} notes={props.notes} editing={editing()?.comparison.newPath === path ? editing() : undefined} onEdited={() => setEditing(undefined)} onFocus={() => { current = path; }} target={props.target?.path === path ? props.target : undefined} arrived={props.arrived} onDrawn={() => { setDrawn(true); props.onReady(); resume(); }} keys={api => { parted.add(path, api, at()); resume(); }} recover={props.recover} />;

      return <section class="module-file" data-path={path} data-folded={folded() ? "true" : undefined} style={folded() || drawn() ? undefined : { "min-block-size": `calc(var(--space-5) * ${expectedLines(fileOf(path))})` }} ref={element => { section = element; sections.set(path, element); observer?.observe(element); resizing?.observe(element); }}>
        <Show when={fileOf(path)}>{file => <FileLine file={file()} folded={folded()} changed={props.folds.changed(file())} toggle={() => props.folds.toggle(file())} />}</Show>
        <Show when={!folded()}>
          <Show when={props.record} fallback={reader(undefined, () => 0)}>{record => <Parts record={record()} file={fileOf(path)} reader={reader} />}</Show>
        </Show>
      </section>;
    }}</For>
    </div>
    <NoteBatch fallback={() => here()?.focus()} recover={props.recover} id={props.id} name={props.name} notes={props.notes} comparison={undefined} readOf={path => readers.get(path)?.read()} edit={note => { if (isItem(note)) compose({ item: note.item, editing: note }); else setEditing(note); }} />
  </div>;
};
