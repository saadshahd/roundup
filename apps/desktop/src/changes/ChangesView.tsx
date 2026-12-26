import { surfaceRank } from "../state/surfaceStack";
import { createChunked, firstRows, rowCount } from "./mountChunks";
import { firstScreenDrawn, mountDeferred, unmountDeferred } from "../state/viewHold";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { lazyOnIdle } from "../app/idleChunks";
import { createEffect, createMemo, createSignal, createStore, flush, For, Loading, onSettled, Show, untrack } from "solid-js";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import type { Events } from "../app/events";
import type { AppSeam } from "../app/seam";
import { BlockedFailure } from "../ink/MountedLine";
import { StateMark } from "../ink/StateMark";
import { captureFocus, focusTarget, returnFocus } from "../keys/focus";
import { activationSource, registerKeys, type ActivationSource } from "../keys/registry";
import { useConnectedProject } from "../state/connectedProject";
import type { JSX } from "@solidjs/web";
import { SegmentGroup } from "../ui/SegmentGroup";
import { copy } from "./copy";
import { createRemoteMain } from "./remote";
import { RemoteChip } from "./RemoteChip";
import { loadReader } from "./chunks";
import { isItem, notesFor, type Note } from "./notes";
import type { DiffTarget } from "./NoteBatch";
import { groupTarget, itemNotes, outdatedItem } from "./itemNotes";
import type { ScrollKeys } from "./ModuleScroll";
import { createOpenAt } from "./editor";
import { createLate } from "./late";
import { ChangeMap } from "./ChangeMap";
import { ChangedTree, moduleKey, noiseKey, noteOnRow } from "./ChangedTree";
import { createFind, FindField } from "./Find";
import { createFolds } from "./folds";
import { groupLens, lensAfter, LENSES, OVERVIEW, type Lens } from "./lens";
import { createLanding } from "./landing";
import { noiseOf, type Grouped } from "./modules";
import { Overview } from "./Overview";
import { createCallPaths } from "./callPaths";
import { reachKey, type Reach } from "./owned";
import { SymbolStates } from "./ChangedSymbols";
import { unfoldedRows } from "./unfold";
import { createRepeatScan, placeCounts, type Span } from "./repeats";
import { createSpots, sourceCounts } from "./spots";
import { RepeatStates } from "./RepeatStates";
import type { OwnedGroupKey } from "@contracts/agent/OwnedGroupKey";
import type { DiffKeys } from "./DiffReader";
import { createJump } from "./NoteBatch";
import "./styles.css";

const ModuleScroll = lazyOnIdle("changes.reader", () => loadReader().then(module => module.ModuleScroll));

const neighbourOf = (before: readonly string[], list: readonly string[], gone: string) => {
  const pool = gone.startsWith("n:") ? before : before.filter(each => !each.startsWith("n:"));
  const at = pool.indexOf(gone);

  return pool.slice(at + 1).find(each => list.includes(each)) ?? pool.slice(0, at).reverse().find(each => list.includes(each));
};

const createLeaving = (watch: () => { list: string[]; key: string }, open: () => string | undefined, leave: (neighbour: string | undefined) => void) => {
  const [left, setLeft] = createSignal<string>();
  let before: string[] = [];
  let source = "";

  createEffect(watch, ({ list, key }) => {
    const chosen = untrack(open);
    const was = chosen !== undefined && before.includes(chosen) ? chosen : undefined;
    const gone = key === source && was !== undefined && !list.includes(was) ? was : undefined;

    if (gone !== undefined) {
      if (gone !== OVERVIEW) setLeft(gone);
      leave(neighbourOf(before, list, gone));
    } else if (key !== source) setLeft(undefined);

    source = key;
    before = list;
  });

  return [left, setLeft] as const;
};

type KeyActions = { overview: () => void; jump: () => void; read: (direction: 1 | -1) => void; step: (direction: 1 | -1) => void; lens: (step: 1 | -1) => void; find: () => void; enter: () => void; noteRow: () => void; diff: () => DiffKeys | undefined; toggleHelp: () => void; open: (path: string, at: { side: "old" | "new"; line: number }) => void };

const registerChangesKeys = (section: () => HTMLElement | undefined, actions: KeyActions) => registerKeys({ kind: "region", element: section }, [
  { chords: ["j"], when: event => !typing(event), run: event => { event.preventDefault(); actions.step(1); } },
  { chords: ["k"], when: event => !typing(event), run: event => { event.preventDefault(); actions.step(-1); } },
  { chords: ["l"], when: event => !typing(event), run: event => { event.preventDefault(); actions.lens(1); } },
  { chords: ["Shift+l"], when: event => !typing(event), run: event => { event.preventDefault(); actions.lens(-1); } },
  { chords: ["/"], when: event => !typing(event), run: event => { event.preventDefault(); actions.find(); } },
  { chords: ["]"], when: event => !typing(event), run: event => { event.preventDefault(); actions.diff()?.step(1); } },
  { chords: ["["], when: event => !typing(event), run: event => { event.preventDefault(); actions.diff()?.step(-1); } },
  { chords: ["Space"], when: event => readsOn(event), run: event => { event.preventDefault(); actions.read(1); } },
  { chords: ["Shift+Space"], when: event => readsOn(event), run: event => { event.preventDefault(); actions.read(-1); } },
  { chords: ["x"], when: event => !typing(event), run: event => { event.preventDefault(); actions.diff()?.reveal(); } },
  { chords: ["n"], when: event => inDiff(event), run: event => { event.preventDefault(); actions.diff()?.note(); } },
  { chords: ["n"], when: event => inTree(event), run: event => { event.preventDefault(); actions.noteRow(); } },
  { chords: ["e"], when: event => inDiff(event), run: event => { event.preventDefault(); actions.diff()?.edit(); } },
  { chords: ["Delete", "Backspace"], when: event => inDiff(event), run: event => { event.preventDefault(); actions.diff()?.remove(); } },
  { chords: ["Enter"], when: event => onContent(event), run: event => {
    event.preventDefault();

    const at = actions.diff()?.at();

    if (at) actions.open(at.path, at);
  } },
  { chords: ["g"], when: event => !typing(event), run: event => { event.preventDefault(); actions.jump(); } },
  { chords: ["h"], when: event => !typing(event), run: event => { event.preventDefault(); actions.overview(); } },
  { chords: ["?", "Shift+?"], when: event => !typing(event), run: event => { event.preventDefault(); actions.toggleHelp(); } },
  { chords: ["Tab"], when: event => event.target instanceof Element && event.target.closest(".changes-tree") !== null, run: event => { event.preventDefault(); actions.enter(); } },
]);

const nameOf = (repo: string, root: string) => repo.startsWith(`${root}/`) ? repo.slice(root.length + 1) : repo.split("/").filter(Boolean).at(-1) ?? repo;

const inDiff = (event: KeyboardEvent) => !typing(event) && event.target instanceof Element && event.target.closest(".diff-reader") !== null;

const inTree = (event: KeyboardEvent) => !typing(event) && event.target instanceof Element && event.target.closest(".changes-tree") !== null;

const onContent = (event: KeyboardEvent) => !typing(event) && event.target instanceof Element && event.target.closest(".diff-content") !== null && event.target.closest("button, a") === null;

const readsOn = (event: KeyboardEvent) => !typing(event) && event.target instanceof Element && event.target.closest("button, a, input, select, textarea, [role=radio], [role=switch]") === null && (event.target.closest(".changes-tree, .module-pane") !== null || event.target.matches(".changes-view"));

const typing = (event: KeyboardEvent) => event.target instanceof Element && event.target.closest("input, textarea, [contenteditable]:not([contenteditable=false])") !== null;

type Memory = ReturnType<ReturnType<typeof useConnectedProject>["changePlaces"]["of"]>;

const placesOf = (memory: Memory, at: (key: string) => string) => ({
  places: {
    get: (file: string) => memory.places.get(at(file)),
    set: (file: string, place: NonNullable<ReturnType<typeof memory.places.get>>) => { memory.places.set(at(file), place); },
  },
  scroll: (key: string) => ({
    get: () => memory.places.get(at(key))?.scroll,
    set: (top: number) => { memory.places.set(at(key), { revision: "", scroll: top, selection: { side: "new", start: 1, end: 1 } }); },
  }),
});

const lensSegmentsOf = (props: { countOf: (lens: Lens) => number }) => LENSES.map(value => {
  const count = createMemo(() => props.countOf(value));

  return { value, get label() { return copy.tabCount(copy.lenses[value], count()); }, content: <>{copy.lenses[value]}<span class="changes-tab-count">{count()}</span></> };
});

const LensTabs = (props: { countOf: (lens: Lens) => number; lens: Lens; onSwitch: (lens: Lens) => void; }) => {
  const segments = lensSegmentsOf(props);

  return <>
    <div class="changes-bar">
      <SegmentGroup label={copy.lens} segments={segments} value={props.lens} onValueChange={props.onSwitch} />
    </div>
  </>;
};

const placeAt = (each: Lens) => (key: string) => key.startsWith("n:") || noiseOf(key) !== undefined ? key : `${each}|${key}`;

type Pane = { key: string; lens: Lens | undefined; source: string };

const lensOf = (pane: Pane): Lens => pane.lens ?? "modules";

const createPanes = (opened: () => string | undefined, lens: () => Lens, source: () => string, allowed: () => boolean) => {
  const view = createMemo(() => {
    const key = opened();

    return key === undefined ? undefined : { key, lens: key.startsWith("n:") ? undefined : lens(), source: source() };
  }, { equals: (a, b) => a?.key === b?.key && a?.lens === b?.lens && a?.source === b?.source });

  const [panes, setPanes] = createSignal<Pane[]>([]);

  createEffect(() => allowed() ? view() : undefined, next => { if (next) setPanes(list => list.includes(next) ? list : [...list, next]); });

  return { panes, ready: (pane: Pane) => setPanes(list => list.includes(pane) && list.at(-1) !== list[0] ? list.slice(list.indexOf(pane)) : list) };
};

const escapeKey = (event: KeyboardEvent, help: boolean, setHelp: (on: boolean) => void, finding: boolean, closeFind: () => void, close: (source: ActivationSource) => void) => {
  if (event.key !== "Escape" || event.defaultPrevented || typing(event)) return;

  if (help) setHelp(false); else if (finding) closeFind(); else close("key");
};

const createOwnedGroup = (id: () => string) => {
  const { owned } = useConnectedProject();

  const groups = () => {
    const read = owned.read(id());

    return read?.failure === null ? read.groups : [];
  };

  const [active, setActive] = createSignal(0);
  const group = () => groups()[active()] ?? groups()[0];

  const groupKey = createMemo(() => { const open = group();

    return open && { repo: open.repo, branch: open.branch, checkout: open.checkout, base_commit: open.base_commit }; }, { equals: (a, b) => a?.repo === b?.repo && a?.checkout === b?.checkout && a?.base_commit === b?.base_commit });

  return { groups, active, setActive, group, groupKey };
};

type Analyses = { app: AppSeam; events: Events; id: string; files: () => readonly ChangedFile[]; ready: () => boolean; lens: () => Lens; group: () => OwnedGroupKey | undefined };

const createAnalyses = (input: Analyses) => {
  const at = createMemo((): Reach | null => {
    const group = input.group();

    return group ? { group } : null;
  }, { equals: (a, b) => reachKey(a) === reachKey(b) });

  const calls = createCallPaths({ app: input.app, events: input.events, id: input.id, at, ready: input.ready });
  const lensed = createLensed(input.files);
  const repeats = createRepeatScan({ app: input.app, events: input.events, id: input.id, on: at, ready: input.ready });
  const spots = createSpots({ app: input.app, events: input.events, id: input.id, on: () => input.group() !== undefined, ready: input.ready, group: input.group });
  const spotted = createMemo(() => [...repeats.spots(), ...spots.list()]);
  const repeatTotals = createMemo(() => placeCounts(lensed(input.lens()), repeats.spots()));
  const spotTotals = createMemo(() => sourceCounts(lensed(input.lens()), spots.list()));

  return { calls, lensed, repeats, repeatTotals, spots, spotted, spotTotals, again: () => { calls.reset(); repeats.again(); spots.again(); } };
};

const createComparison = (id: () => string, groupFiles: () => readonly ChangedFile[] | undefined) => {
  const { owned } = useConnectedProject();

  const files = (): readonly ChangedFile[] => groupFiles() ?? [];
  const pending = () => owned.read(id()) === undefined;
  const failure = () => owned.read(id())?.failure ?? null;
  const late = createLate(pending);

  const missing = () => (failure() ?? "").startsWith("worktree_missing");
  const [checked, setChecked] = createSignal(false);
  let asked = false;

  createEffect(() => owned.read(id()), () => {
    if (asked) setChecked(true);
    asked = false;
  });

  const reload = () => owned.refresh(id());

  const retry = () => {
    asked = true;
    void reload();
  };

  return { files, pending, failure, late, missing, checked, retry, reload };
};

export const createLensed = (files: () => readonly ChangedFile[]) => {
  const modules = createMemo(() => groupLens(files(), "modules"));
  const logic = createMemo(() => groupLens(files(), "logic"));
  const tests = createMemo(() => groupLens(files(), "tests"));
  const grouped = { modules, logic, tests } as const satisfies Record<Lens, () => Grouped>;

  return (each: Lens): Grouped => grouped[each]();
};

const KeysHelp = () => <section class="changes-keys" aria-label={copy.keys}>
  <ul>
    <For each={copy.keysList}>{what => <li>{what}</li>}</For>
  </ul>
</section>;

const createDots = (input: { files: (key: string) => readonly string[]; spans: () => readonly Span[]; notes: () => readonly Note[]; open: (key: string, file?: string) => void; focusRow: (key: string) => void }) => {
  const [aim, setAim] = createSignal<DiffTarget>();

  const open = (key: string) => {
    const paths = input.files(key);
    const lines = input.spans().map(span => ({ path: span.path, side: "new" as const, line: span.start }));
    const noted = input.notes().flatMap(note => isItem(note) ? [] : [{ path: note.comparison.newPath, side: note.side, line: note.start }]);
    const target = [...noted, ...lines].filter(place => paths.includes(place.path)).sort((a, b) => paths.indexOf(a.path) - paths.indexOf(b.path) || a.line - b.line)[0];

    input.open(key, target?.path);
    setAim(target);
    flush();

    if (!target) input.focusRow(key);
  };

  return { aim, open, arrived: () => setAim(undefined) };
};

const stepFrom = (order: string[], current: string | undefined, direction: 1 | -1) => {
  const at = order.indexOf(current ?? "");

  return at !== -1 ? order[(at + direction + order.length) % order.length] : order[direction === 1 ? 0 : order.length - 1];
};

const focusEntry = (section: HTMLElement | undefined) => section?.querySelector<HTMLElement>(".changes-overview [data-entry]")?.focus();

const itemAfter = (key: string, lens: Lens, listed: Grouped, lensed: (lens: Lens) => Grouped): { lens: Lens; key: string } | undefined => {
  const order = listed.modules.map(module => moduleKey(module.name));
  const at = order.indexOf(key);

  if (at === -1) return undefined;
  const next = order[at + 1];

  if (next !== undefined) return { lens, key: next };
  const later = LENSES.slice(LENSES.indexOf(lens) + 1).find(each => lensed(each).modules.length > 0);
  const first = later && lensed(later).modules[0];

  return later && first ? { lens: later, key: moduleKey(first.name) } : undefined;
};

const afterMount = () => {
  const [drawn, setDrawn] = createSignal(false);

  onSettled(() => {
    const id = setTimeout(() => setDrawn(true));

    return () => clearTimeout(id);
  });

  return drawn;
};

const baseName = (base: string | undefined) => base === "since the Agent started" ? copy.baseStarted : base === "the local main" ? copy.baseLocal : copy.remoteMain;


const CornerCells = (props: { remote: ReturnType<typeof createRemoteMain>; note: string | null; close: (source: ActivationSource) => void }) => <>
  <Show when={props.remote.chip()}>{chip => <Show when={chip().kind === "moved" || chip().kind === "fetching" || chip().kind === "failed"}><RemoteChip chip={chip()} fetch={props.remote.fetch} retry={props.remote.retry} /></Show>}</Show>
  <StateMark text={props.note} />
  <IconButton aria-label={copy.closeChanges} onClick={event => props.close(activationSource(event))}><Icon name="x" /></IconButton>
</>;

const createCorner = (cells: () => JSX.Element) => {
  const [heads, setHeads] = createStore<Record<string, true>>({});

  const InRow = (cell: { pane: string }) => {
    onSettled(() => {
      const pane = cell.pane;

      setHeads(draft => { draft[pane] = true; });

      return () => setHeads(draft => { delete draft[pane]; });
    });

    return <div class="changes-corner" data-placed="row">{cells()}</div>;
  };

  const InView = () => <Show when={Object.keys(heads).length === 0}><div class="changes-corner" data-placed="view">{cells()}</div></Show>;

  return { InRow, InView };
};

const Surface = (props: { id: string; name: string }) => {
  const { app, events, hasView, hideView, showView, project, drafts, changePlaces } = useConnectedProject();
  const notes = notesFor(app, project.path, drafts);

  const { groups, active, setActive, group, groupKey } = createOwnedGroup(() => props.id);

  const memory = changePlaces.of(untrack(() => props.id));
  const [picked, setPicked] = createSignal<string | undefined>(memory.open);
  const [start, setStart] = createSignal<string>();
  const [lens, setLens] = createSignal<Lens>(memory.lens);

  const { files, pending, failure, late, missing, checked, retry, reload } = createComparison(() => props.id, () => group()?.files);

  const [painted, setPainted] = createSignal(false);

  const { calls, lensed, repeats, repeatTotals, spots, spotted, spotTotals, again } = createAnalyses({ app, events, id: untrack(() => props.id), files, ready: () => painted() && !pending() && failure() === null && files().length > 0, lens, group: groupKey });

  const listing = () => lensed(lens());
  const folds = createFolds(untrack(() => props.id), files);

  const rowsOf = (each: Grouped) => files().length === 0 ? [] : [...each.modules.map(module => moduleKey(module.name)), ...each.noise.flatMap(noise => noise.files.map(file => noiseKey(file.path)))];

  const rows = () => rowsOf(listing());

  const opened = createLanding({ signature: () => `${active()}|${groupKey()?.repo}|${groupKey()?.branch}|${lens()}|${rows().join("\0")}`, rows, modules: () => listing().modules, picked, setPicked });

  const [cut, setCut] = createSignal(!("startViewTransition" in document));

  const { panes, ready: paneReady } = createPanes(opened, lens, () => `${active()}`, cut);

  const ready = (pane: Pane) => { paneReady(pane); setPainted(true); };

  const itemOf = (key: string, each: Lens) => lensed(each).modules.find(module => moduleKey(module.name) === key);

  const itemFor = (pane: Pane) => {
    const module = itemOf(pane.key, lensOf(pane));

    return module && groupTarget(module);
  };

  const openFiles = (key: string, each: Lens): readonly ChangedFile[] => key.startsWith("m:") ? itemOf(key, each)?.files ?? [] : files().filter(file => noiseKey(file.path) === key);

  createEffect(opened, file => { memory.open = file; });

  createEffect(lens, each => { memory.lens = each; });

  let diffKeys: ScrollKeys | undefined;

  const remote = createRemoteMain(app, untrack(() => props.id), () => !pending(), () => {
    void reload().then(() => {
      again();
      diffKeys?.reload();
    });
  });

  const from = () => baseName(group()?.base);

  const empty = () => !pending() && failure() === null && files().length === 0;

  let section: HTMLElement | undefined;
  let focusTree = (_path: string) => {};

  let treeFocus = (): string | undefined => undefined;

  const [left, setLeft] = createLeaving(() => ({ list: rows(), key: `${active()}|${lens()}` }), picked, neighbour => {
    setPicked(neighbour);
    setStart(undefined);
    flush();

    if (neighbour) focusTree(neighbour); else section?.focus();
  });

  const choosePath = (key: string, file?: string) => {
    if (key !== untrack(opened)) setLeft(undefined);
    setPicked(key);
    setStart(file);
  };

  const find = createFind({ files, listing, opened, view: () => section, focusTree: key => focusTree(key), treeFocus: () => treeFocus(), choose: choosePath });


  const openAt = createOpenAt(app, () => group()?.checkout, files);

  const dots = createDots({ files: key => openFiles(key, lens()).map(file => file.path), spans: () => [...repeats.spots(), ...spots.list()], notes: () => notes.all(props.id), open: choosePath, focusRow: key => focusTree(key) });

  const [help, setHelp] = createSignal(false);

  const step = (direction: 1 | -1) => {
    const next = stepFrom(find.grouped().modules.map(module => moduleKey(module.name)), opened(), direction);

    if (next !== undefined) { choosePath(next); focusTree(next); }
  };

  const readOn = (direction: 1 | -1) => {
    const key = opened();

    if (key === undefined || key === OVERVIEW || !diffKeys?.page(direction) || direction !== 1) return;
    const next = itemAfter(key, lens(), find.grouped(), lensed);

    if (next === undefined) return;

    if (next.lens !== lens()) setLens(next.lens);
    choosePath(next.key);
    flush();
    focusTree(next.key);
  };

  const switchLens = (next: Lens) => {
    if (next === lens()) return;

    const inList = document.activeElement?.closest(".changes-tree") != null;
    const chosen = picked();

    if (chosen !== undefined && chosen !== OVERVIEW && !rowsOf(lensed(next)).includes(chosen)) setPicked(undefined);
    setStart(undefined);
    setLens(next);
    flush();

    if (inList) focusTree(opened() ?? OVERVIEW);
  };

  const enter = () => { if (opened() === OVERVIEW) focusEntry(section); else diffKeys?.focus(); };

  const openPath = (path: string) => {
    const inModule = (each: Lens) => lensed(each).modules.find(module => module.files.some(file => file.path === path));
    const here = inModule(lens());
    const module = here ?? inModule("modules");
    const key = noiseOf(path) === undefined && module ? moduleKey(module.name) : noiseKey(path);

    if (noiseOf(path) === undefined && !here && module) switchLens("modules");

    if (rowsOf(lensed(lens())).includes(key)) choosePath(key, path);
  };

  const jump = createJump({ id: untrack(() => props.id), notes, files, keys: () => diffKeys, itemOutdated: note => outdatedItem(note, files()), section: () => section, open: openPath });

  const arrived = () => { jump.arrived(); dots.arrived(); };

  registerChangesKeys(() => section, { overview: () => showOverview(), jump: jump.open, read: readOn, step, lens: change => switchLens(lensAfter(lens(), change)), find: find.open, enter, noteRow: () => noteOnRow(treeFocus(), listing().modules, opened(), diffKeys), diff: () => diffKeys, toggleHelp: () => setHelp(on => !on), open: openAt });

  const iconId = untrack(() => props.id);

  const close = (source: ActivationSource = "pointer") => {
    hideView("changes", source, { after: () => returnFocus(focusTarget(`changes.icon.${iconId}`) ?? null) });
  };

  const showOverview = () => { choosePath(OVERVIEW); flush(); focusEntry(section); };

  const onKeyDown = (event: KeyboardEvent) => escapeKey(event, help(), setHelp, find.finding(), find.close, close);

  const initialFocus = captureFocus();

  onSettled(() => { initialFocus(() => section?.focus()); });

  const treeDrawn = afterMount();
  const chunked = createChunked(() => rowCount(find.grouped()));

  createEffect(() => treeDrawn() && (files().length > 0 || failure() !== null), drawn => {
    if (!drawn) return;

    firstScreenDrawn();
    requestAnimationFrame(() => requestAnimationFrame(() => setCut(true)));
  });

  createEffect(empty, isEmpty => { if (isEmpty) firstScreenDrawn(); });

  const cornerNote = () => failure() !== null && missing() && checked() ? copy.stillMissing : pending() && late() ? copy.comparing : empty() ? copy.noChangesAgainst(from()) : gone(left());
  const gone = (path: string | undefined) => path ? copy.fileGone(path.slice(2), from()) : null;

  const corner = createCorner(() => <CornerCells remote={remote} note={cornerNote()} close={close} />);

  return <section class="changes-view" hidden={!hasView("changes")} aria-label={copy.changes} tabindex="-1" onKeyDown={onKeyDown} ref={element => { section = element; }}>
    <corner.InView />
    <Show when={failure() !== null}>
      <BlockedFailure message={missing() ? copy.folderGone(props.name) : `${copy.compareFailed(from(), copy.changes)}: ${failure()}`} recover={{ run: retry }} />
    </Show>
    <Show when={help()}><KeysHelp /></Show>
    {jump.list()}
    <div class="changes-body">
      <div class="changes-side">
        <Show when={groups().length > 1}>
          <ul class="changes-groups" aria-label={copy.changeGroups}>
            <For each={groups()}>{(each, index) => <li><button type="button" data-button="quiet" aria-pressed={group() === each ? "true" : "false"} onClick={() => { setActive(index()); setPicked(undefined); }}>{copy.groupLabel(nameOf(each.repo, project.path), each.branch)}</button></li>}</For>
          </ul>
        </Show>
        <Show when={files().length > 0}>
          <LensTabs countOf={each => lensed(each).modules.length} lens={lens()} onSwitch={switchLens} />
          <RepeatStates scan={repeats} />
          <FindField find={find} />
          <ChangeMap items={find.grouped().modules} open={opened()} onOpen={key => { choosePath(key); flush(); focusTree(key); }}><Show when={treeDrawn()}><ChangedTree grouped={firstRows(find.grouped(), chunked(), opened())} lens={lens()} finding={find.letters() !== ""} itemNotes={itemNotes(notes.all(props.id))} repeats={repeatTotals()} sources={spotTotals()} selected={opened()} unfolded={item => unfoldedRows(lens(), item, calls.done())} states={item => lens() === "logic" ? <SymbolStates item={item} calls={calls} /> : undefined} onAim={aim => jump.aimAt(aim.target)} controls={controls => { focusTree = controls.focus; treeFocus = controls.focused; }} onChoose={choosePath} onEdit={openAt} onDot={dots.open} /></Show></ChangeMap>
          <Show when={find.letters() !== "" && find.grouped().modules.length === 0 && find.grouped().noise.length === 0}><p class="changes-nomatch">{copy.noFileMatches(find.letters(), copy.lenses[lens()])}</p></Show>
        </Show>
      </div>
      <For each={panes()}>{pane => {
        const { places, scroll } = placesOf(memory, placeAt(lensOf(pane)));

        return <div class="module-slot" data-pending={panes().length > 1 && panes().at(-1) === pane ? "true" : "false"}>
          <Show when={pane.key === OVERVIEW} fallback={<Loading><ModuleScroll corner={pane === panes()[0] ? <corner.InRow pane={pane.key} /> : undefined} id={props.id} name={props.name} files={openFiles(pane.key, lensOf(pane))} start={start()} item={itemFor(pane)} itemOutdated={jump.itemOutdated} target={jump.aim() ?? dots.aim()} arrived={arrived} scroll={scroll(pane.key)} places={places} keys={api => { if (panes().at(-1) === pane) diffKeys = api; }} onReady={() => ready(pane)} to="tree" group={groupKey()} folds={folds} notes={notes} recover={() => showView("notes")} open={openAt} spots={spotted()} /></Loading>}>
            <Overview corner={pane === panes()[0] ? <corner.InRow pane={pane.key} /> : undefined} spots={spots.list()} lens={lensOf(pane)} grouped={lensed(lensOf(pane))} listed={path => files().some(file => file.path === path)} choose={key => { choosePath(key); flush(); focusTree(key); }} back={() => { const first = rows()[0];

 if (first !== undefined) focusTree(first); }} ready={() => { diffKeys = undefined; ready(pane); }} />
          </Show>
        </div>;
      }}</For>
    </div>
  </section>;
};

export const ChangesView = () => {
  const { rail, hasView } = useConnectedProject();

  const agent = createMemo(() => {
    const node = rail.nodes.find(candidate => candidate.id === rail.selected());

    return node?.kind === "agent" ? { id: node.id, name: node.name } : null;
  }, { equals: (a, b) => a?.id === b?.id && a?.name === b?.name });

  return <Show when={(hasView("changes") || unmountDeferred()) && !mountDeferred() && surfaceRank("settings") === 0 ? agent() : null} keyed>{each => <Loading><Surface id={each.id} name={each.name} /></Loading>}</Show>;
};
