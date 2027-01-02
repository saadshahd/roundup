import { surfaceRank } from "../state/surfaceStack";
import { createChunked, firstRows, rowCount } from "./mountChunks";
import { firstScreenDrawn, mountDeferred, unmountDeferred } from "../state/viewHold";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { lazyOnIdle } from "../app/idleChunks";
import { createEffect, createMemo, createSignal, flush, For, Loading, onSettled, Show, untrack } from "solid-js";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import type { Events } from "../app/events";
import type { AppSeam } from "../app/seam";
import { captureFocus, focusTarget, returnFocus } from "../keys/focus";
import { activationSource, registerKeys, type ActivationSource } from "../keys/registry";
import { useConnectedProject } from "../state/connectedProject";
import { fileReadWhy } from "../app/refusalCopy";
import { PaneLine } from "./PaneLine";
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
import { ChangedTree, Counts, noteOnRow } from "./ChangedTree";
import { createFind, FindField } from "./Find";
import { createFolds } from "./folds";
import { createLanding } from "./landing";
import { groupKey, groupModules, isQuiet, type Grouped } from "./modules";
import { groupsOf, reachKey, type Reach } from "./owned";
import { createRepeatScan, placeCounts, type Span } from "./repeats";
import { createSpots, sourceCounts } from "./spots";
import { SpotList } from "./SpotLine";
import type { OwnedGroupKey } from "@contracts/agent/OwnedGroupKey";
import type { DiffKeys } from "./DiffReader";
import { createJump } from "./NoteBatch";
import "./styles.css";

const ModuleScroll = lazyOnIdle("changes.reader", () => loadReader().then(module => module.ModuleScroll));

const neighbourOf = (before: readonly string[], list: readonly string[], gone: string) => {
  const at = before.indexOf(gone);

  return before.slice(at + 1).find(each => list.includes(each)) ?? before.slice(0, at).reverse().find(each => list.includes(each));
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
      setLeft(gone);
      leave(neighbourOf(before, list, gone));
    } else if (key !== source) setLeft(undefined);

    source = key;
    before = list;
  });

  return [left, setLeft] as const;
};

type KeyActions = { jump: () => void; read: (direction: 1 | -1) => void; step: (direction: 1 | -1) => void; find: () => void; enter: () => void; noteRow: () => void; diff: () => DiffKeys | undefined; toggleHelp: () => void; open: (path: string, at: { side: "old" | "new"; line: number }) => void };

const registerChangesKeys = (section: () => HTMLElement | undefined, actions: KeyActions) => registerKeys({ kind: "region", element: section }, [
  { chords: ["j"], when: event => !typing(event), run: event => { event.preventDefault(); actions.step(1); } },
  { chords: ["k"], when: event => !typing(event), run: event => { event.preventDefault(); actions.step(-1); } },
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

const scrollOf = (memory: Memory, key: string) => ({
  get: () => memory.places.get(key)?.scroll,
  set: (top: number) => { memory.places.set(key, { revision: "", scroll: top, selection: { side: "new", start: 1, end: 1 } }); },
});

type Pane = { key: string; source: string };

const createPanes = (opened: () => string | undefined, source: () => string, allowed: () => boolean) => {
  const view = createMemo(() => {
    const key = opened();

    return key === undefined ? undefined : { key, source: source() };
  }, { equals: (a, b) => a?.key === b?.key && a?.source === b?.source });

  const [panes, setPanes] = createSignal<Pane[]>([]);

  createEffect(() => allowed() ? view() : undefined, next => { if (next) setPanes(list => list.includes(next) ? list : [...list, next]); });

  return { panes, ready: (pane: Pane) => setPanes(list => list.includes(pane) && list.at(-1) !== list[0] ? list.slice(list.indexOf(pane)) : list) };
};

const escapeKey = (event: KeyboardEvent, help: boolean, setHelp: (on: boolean) => void, finding: boolean, closeFind: () => void, close: (source: ActivationSource) => void) => {
  if (event.key !== "Escape" || event.defaultPrevented || typing(event)) return;

  if (help) setHelp(false); else if (finding) closeFind(); else close("key");
};

const createOwnedGroup = (id: () => string, record: boolean) => {
  const { owned } = useConnectedProject();

  const groups = () => groupsOf(owned.read(id()));

  const [active, setActive] = createSignal(0);
  const group = () => groups()[active()] ?? groups()[0];

  const ownedKey = createMemo(() => { const open = record ? undefined : group();

    return open && { repo: open.repo, branch: open.branch, checkout: open.checkout, base_commit: open.base_commit }; }, { equals: (a, b) => a?.repo === b?.repo && a?.checkout === b?.checkout && a?.base_commit === b?.base_commit });

  return { groups, active, setActive, group, ownedKey };
};

type Analyses = { app: AppSeam; events: Events; id: string; files: () => readonly ChangedFile[]; ready: () => boolean; group: () => OwnedGroupKey | undefined };

const createAnalyses = (input: Analyses) => {
  const at = createMemo((): Reach | null => {
    const group = input.group();

    return group ? { group } : null;
  }, { equals: (a, b) => reachKey(a) === reachKey(b) });

  const listing = createMemo(() => groupModules(input.files()));
  const repeats = createRepeatScan({ app: input.app, events: input.events, id: input.id, on: at, ready: input.ready });
  const spots = createSpots({ app: input.app, events: input.events, id: input.id, on: () => input.group() !== undefined, ready: input.ready, group: input.group });
  const spotted = createMemo(() => [...repeats.spots(), ...spots.list()]);
  const repeatTotals = createMemo(() => placeCounts(listing(), repeats.spots()));
  const spotTotals = createMemo(() => sourceCounts(listing(), spots.list()));

  return { listing, repeats, repeatTotals, spots, spotted, spotTotals, again: () => { repeats.again(); spots.again(); } };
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

type Stop = { key: string; path: string };

const stopsOf = (listed: Grouped, unfolded: (key: string) => boolean): Stop[] => listed.flatMap(group => (isQuiet(group.kind) && !unfolded(groupKey(group)) ? group.files.slice(0, 1) : group.files).map(file => ({ key: groupKey(group), path: file.path })));

const stopFrom = (stops: readonly Stop[], key: string | undefined, path: string | undefined, direction: 1 | -1) => {
  const exact = stops.findIndex(stop => stop.key === key && stop.path === path);
  const at = exact === -1 ? stops.findIndex(stop => stop.key === key) : exact;

  return at === -1 && direction === -1 ? stops.at(-1) : stops[(at + direction + stops.length) % stops.length];
};

const totalsOf = (listed: Grouped) => ({
  added: listed.reduce((sum, group) => sum + group.added, 0),
  removed: listed.reduce((sum, group) => sum + group.removed, 0),
});

const afterMount = () => {
  const [drawn, setDrawn] = createSignal(false);

  onSettled(() => {
    const id = setTimeout(() => setDrawn(true));

    return () => clearTimeout(id);
  });

  return drawn;
};

const baseName = (base: string | undefined) => base === "since the Agent started" ? copy.baseStarted : base === "the local main" ? copy.baseLocal : copy.remoteMain;

const Surface = (props: { id: string; name: string; record: boolean }) => {
  const { app, events, hasView, hideView, showView, project, drafts, changePlaces, rail } = useConnectedProject();
  const record = untrack(() => props.record);
  const notes = notesFor(app, project.path, drafts);

  const { groups, active, setActive, group, ownedKey } = createOwnedGroup(() => props.id, record);

  const memory = changePlaces.of(untrack(() => props.id));
  const [picked, setPicked] = createSignal<string | undefined>(memory.open);
  const [start, setStart] = createSignal<{ path: string }>();
  const [current, setCurrent] = createSignal<string>();

  const { files, pending, failure, late, missing, checked, retry, reload } = createComparison(() => props.id, () => group()?.files);

  void untrack(() => reload());

  const [painted, setPainted] = createSignal(false);

  const { listing, repeats, repeatTotals, spots, spotted, spotTotals, again } = createAnalyses({ app, events, id: untrack(() => props.id), files, ready: () => painted() && !pending() && failure() === null && files().length > 0, group: ownedKey });

  const folds = createFolds(untrack(() => props.id), files);

  const rows = () => listing().map(groupKey);

  const opened = createLanding({ signature: () => `${active()}|${group()?.repo}|${group()?.branch}|${rows().join("\0")}`, rows, picked, setPicked });

  const [cut, setCut] = createSignal(!("startViewTransition" in document));

  const { panes, ready: paneReady } = createPanes(opened, () => `${active()}`, cut);

  const ready = (pane: Pane) => { paneReady(pane); setPainted(true); };

  const itemOf = (key: string | undefined) => listing().find(each => groupKey(each) === key);

  const targetOf = (key: string | undefined) => {
    const item = itemOf(key);

    return item?.kind === "module" ? groupTarget(item) : undefined;
  };

  const openFiles = (key: string): readonly ChangedFile[] => itemOf(key)?.files ?? [];

  createEffect(opened, key => { memory.open = key; });

  let diffKeys: ScrollKeys | undefined;

  const remote = createRemoteMain(app, untrack(() => props.id), () => !record && !pending(), () => {
    void reload().then(() => {
      again();
      diffKeys?.reload();
    });
  });

  const from = () => record ? copy.baseStarted : baseName(group()?.base);

  const empty = () => !pending() && failure() === null && files().length === 0;

  let section: HTMLElement | undefined;
  let focusTree = (_key: string, _path?: string) => {};

  let treeUnfolded = (_key: string): boolean => false;

  let treeFocus = (): string | undefined => undefined;

  const [left, setLeft] = createLeaving(() => ({ list: rows(), key: `${active()}` }), picked, neighbour => {
    setPicked(neighbour);
    setStart(undefined);
    flush();

    if (neighbour) focusTree(neighbour); else section?.focus();
  });

  const choosePath = (key: string, file?: string) => {
    if (key !== untrack(opened)) setLeft(undefined);
    setPicked(key);
    setCurrent(file);
    setStart(file === undefined ? undefined : { path: file });
  };

  const chooseRow = (key: string, file?: string, read?: boolean) => {
    choosePath(key, file);

    if (read) folds.show(file);
  };

  const find = createFind({ files, listing, opened, view: () => section, focusTree: (key, path) => focusTree(key, path), treeFocus: () => treeFocus(), choose: choosePath });

  const openAt = createOpenAt(app, () => record ? undefined : group()?.checkout, files);

  const dots = createDots({ files: key => openFiles(key).map(file => file.path), spans: () => [...repeats.spots(), ...spots.list()], notes: () => notes.all(props.id), open: (key, path) => chooseRow(key, path, true), focusRow: key => focusTree(key) });

  const [help, setHelp] = createSignal(false);

  const step = (direction: 1 | -1) => {
    const next = stopFrom(stopsOf(find.grouped(), treeUnfolded), opened(), current() ?? itemOf(opened())?.files[0]?.path, direction);

    if (!next) return;
    choosePath(next.key, next.path);

    if (treeUnfolded(next.key)) folds.show(next.path);
    flush();
    focusTree(next.key, next.path);
  };

  const readOn = (direction: 1 | -1) => {
    if (!diffKeys?.page(direction) || direction !== 1) return;
    const listed = find.grouped();
    const next = listed[listed.findIndex(each => groupKey(each) === opened()) + 1];

    if (!next) return;
    choosePath(groupKey(next), next.files[0]?.path);
    flush();
    focusTree(groupKey(next), next.files[0]?.path);
  };

  const openPath = (path: string) => {
    const owner = listing().find(each => each.files.some(file => file.path === path));

    if (owner) chooseRow(groupKey(owner), path, true);
  };

  const jump = createJump({ id: untrack(() => props.id), notes, files, keys: () => diffKeys, itemOutdated: note => outdatedItem(note, files()), section: () => section, open: openPath });

  const arrived = () => { jump.arrived(); dots.arrived(); };

  registerChangesKeys(() => section, { jump: jump.open, read: readOn, step, find: find.open, enter: () => diffKeys?.focus(), noteRow: () => noteOnRow(treeFocus(), listing(), opened(), diffKeys), diff: () => diffKeys, toggleHelp: () => setHelp(on => !on), open: openAt });

  const iconId = untrack(() => props.id);

  const close = (source: ActivationSource = "pointer") => {
    hideView("changes", source, { after: () => returnFocus(focusTarget(`changes.icon.${iconId}`) ?? null) });
  };

  const onKeyDown = (event: KeyboardEvent) => escapeKey(event, help(), setHelp, find.finding(), find.close, close);

  const initialFocus = captureFocus();

  onSettled(() => { initialFocus(() => section?.focus()); });

  const treeDrawn = afterMount();
  const chunked = createChunked(() => rowCount(find.grouped()), painted);

  createEffect(() => treeDrawn() && (files().length > 0 || failure() !== null), drawn => {
    if (!drawn) return;

    firstScreenDrawn();
    requestAnimationFrame(() => requestAnimationFrame(() => setCut(true)));
  });

  createEffect(empty, isEmpty => { if (isEmpty) firstScreenDrawn(); });

  const gone = () => { const key = left();

 return key?.startsWith("m:") ? copy.fileGone(key.slice(2), from()) : undefined; };

  const totals = createMemo(() => totalsOf(listing()));

  const refusal = () => fileReadWhy(failure() ?? "", copy.folderGone(props.name))?.words ?? `${copy.compareFailed(from(), copy.changes)}.`;

  const state = () => failure() !== null ? missing() ? checked() ? copy.stillMissing : copy.folderGone(props.name) : refusal() : pending() ? late() ? copy.comparing : undefined : empty() ? copy.noChangesLeft : undefined;

  const headNote = () => failure() !== null ? refusal() : gone();

  const agentName = (id: string) => rail.nodes.find(node => node.id === id)?.name ?? id;

  const agentsOf = (file: ChangedFile) => [...new Set((file.parts ?? []).flatMap(part => part.agents.map(agentName)))].join(", ");

  const strays = createMemo(() => { const listed = new Set(files().map(file => file.path));

 return spots.list().filter(spot => !listed.has(spot.path)); });

  return <section class="changes-view" hidden={!hasView("changes")} aria-label={record ? copy.recordTitle(props.name) : copy.changes} tabindex="-1" onKeyDown={onKeyDown} ref={element => { section = element; }}>
    <div class="changes-corner">
      <Show when={targetOf(opened())}>{item => <IconButton aria-label={copy.noteOn.module} onClick={event => diffKeys?.noteItem({ kind: "module", name: item().name }, event.currentTarget)}><Icon name="note-plus" /></IconButton>}</Show>
      <IconButton aria-label={copy.closeChanges} onClick={event => close(activationSource(event))}><Icon name="x" /></IconButton>
    </div>
    <Show when={help()}><KeysHelp /></Show>
    {jump.list()}
    <Show when={files().length > 0 && !missing()} fallback={<div class="changes-state"><PaneLine text={state()} action={failure() === null ? undefined : { label: copy.retry, icon: "rotate-cw", run: retry }} /></div>}>
    <div class="changes-body">
      <div class="changes-side">
        <div class="changes-head">
          <p class="changes-total" role="status" data-note={headNote() === undefined ? undefined : "true"}>{headNote() ?? copy.filesCount(files().length)}</p>
          <Show when={headNote() === undefined}><Counts added={totals().added} removed={totals().removed} /></Show>
          <Show when={failure() !== null}><IconButton aria-label={copy.retry} onClick={retry}><Icon name="rotate-cw" /></IconButton></Show>
          <IconButton aria-label={copy.findFile} aria-pressed={find.finding() ? "true" : "false"} onClick={() => { if (find.finding()) find.close(); else find.open(); }}><Icon name="search" /></IconButton>
        </div>
        <Show when={groups().length > 1}>
          <ul class="changes-groups" aria-label={copy.changeGroups}>
            <For each={groups()}>{(each, index) => <li><button type="button" data-button="quiet" aria-pressed={group() === each ? "true" : "false"} onClick={() => { setActive(index()); setPicked(undefined); }}>{record ? nameOf(each.repo, project.path) : copy.groupLabel(nameOf(each.repo, project.path), each.branch)}</button></li>}</For>
          </ul>
        </Show>
        <FindField find={find} />
        <Show when={treeDrawn()}><ChangedTree grouped={firstRows(find.grouped(), chunked(), opened())} finding={find.letters() !== ""} itemNotes={itemNotes(notes.all(props.id))} repeats={repeatTotals()} sources={spotTotals()} selected={opened()} current={current() ?? itemOf(opened())?.files[0]?.path} controls={controls => { focusTree = controls.focus; treeFocus = controls.focused; treeUnfolded = controls.unfolded; }} onChoose={chooseRow} onEdit={openAt} onDot={dots.open} agents={record ? agentsOf : undefined} /></Show>
        <Show when={find.letters() !== "" && find.grouped().length === 0}><p class="changes-nomatch">{copy.noFileMatches(find.letters())}</p></Show>
        <SpotList spots={strays()} />
        <Show when={!record && remote.chip()}>{chip => <Show when={chip().kind === "moved" || chip().kind === "fetching" || chip().kind === "failed"}><RemoteChip chip={chip()} fetch={remote.fetch} retry={remote.retry} /></Show>}</Show>
      </div>
      <For each={panes()}>{pane => <div class="module-slot" data-pending={panes().length > 1 && panes().at(-1) === pane ? "true" : "false"}>
        <Loading><ModuleScroll id={props.id} name={props.name} files={openFiles(pane.key)} start={start()} onCurrent={path => { if (panes().at(-1) === pane) setCurrent(path); }} item={targetOf(pane.key)} itemOutdated={jump.itemOutdated} target={jump.aim() ?? dots.aim()} arrived={arrived} scroll={scrollOf(memory, pane.key)} places={memory.places} keys={api => { if (panes().at(-1) === pane) diffKeys = api; }} onReady={() => ready(pane)} to="tree" group={ownedKey()} record={record ? { repo: group()?.repo ?? "", nameOf: agentName } : undefined} folds={folds} notes={notes} recover={() => showView("notes")} open={openAt} spots={spotted()} /></Loading>
      </div>}</For>
    </div>
    </Show>
  </section>;
};

export const ChangesView = () => {
  const { rail, hasView } = useConnectedProject();

  const agent = createMemo(() => {
    const node = rail.nodes.find(candidate => candidate.id === rail.selected());

    return node?.kind === "agent" || node?.kind === "workstream" ? { id: node.id, name: node.name, record: node.kind === "workstream" } : null;
  }, { equals: (a, b) => a?.id === b?.id && a?.name === b?.name && a?.record === b?.record });

  return <Show when={(hasView("changes") || unmountDeferred()) && !mountDeferred() && surfaceRank("settings") === 0 ? agent() : null} keyed>{each => <Loading><Surface id={each.id} name={each.name} record={each.record} /></Loading>}</Show>;
};
