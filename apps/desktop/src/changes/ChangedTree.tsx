import { createEffect, createMemo, createSignal, For, onSettled, Show } from "solid-js";
import { Dynamic, type JSX } from "@solidjs/web";
import Copy from "@lucide/solid/icons/copy";
import MessageSquare from "@lucide/solid/icons/message-square";
import { createTreeController, TreeItem, type TreeItemData } from "@ui-sdk/solid/tree";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import { AppTree } from "../ui/TreeView";
import { copy } from "./copy";
import { OVERVIEW, type Lens } from "./lens";
import type { Grouped, ModuleGroup, NoiseKind } from "./modules";
import { isNew, statusText } from "./paths";
import { Tip } from "../ui/Tip";
import { countFor, groupTarget } from "./itemNotes";
import type { ItemNote } from "./notes";
import type { Aim, Unfold } from "./unfold";

export const moduleKey = (name: string) => `m:${name}`;

export const noiseKey = (path: string) => `n:${path}`;

const noiseName: Record<NoiseKind, string> = { generated: copy.generated, lockfile: copy.lockfiles };

export const Counts = (props: { added: number; removed: number }) => <span class="changes-row-counts">{copy.addedLines(props.added)} {copy.removedLines(props.removed)}</span>;

export const Name = (props: { text: string; stale?: boolean | undefined }) => <span class="changes-row-name" data-stale={props.stale ? "true" : undefined}>{props.text}</span>;

type DotSignal = "repeat" | "note";

const signalIcons: Record<DotSignal, typeof Copy> = { repeat: Copy, note: MessageSquare } as const;

const SignalMark = (props: { signal: DotSignal; words: string }) => <Tip kind="changing" text={props.words}>{trigger => <button {...trigger()} type="button" tabindex="-1" class="changes-row-icon" data-signal={props.signal} aria-label={props.words}><Dynamic component={signalIcons[props.signal]} aria-hidden="true" /></button>}</Tip>;

const leafOf = (module: ModuleGroup) => module.name.split("/").at(-1) ?? module.name;

const folderOf = (module: ModuleGroup, shared: ReadonlySet<string>) => {
  if (!shared.has(leafOf(module))) return undefined;

  const parent = module.name.split("/").slice(0, -1).join("/");

  return parent === "" ? copy.rootFolder : `${parent}/`;
};

const fileName = (path: string) => path.split("/").at(-1) ?? path;

const fileFolder = (path: string, shared: ReadonlySet<string>) => {
  if (!shared.has(fileName(path))) return undefined;

  const parent = path.split("/").slice(0, -1).join("/");

  return parent === "" ? copy.rootFolder : `${parent}/`;
};

export const fileValue = (owner: string, path: string) => `f:${owner}\0${path}`;

export const kindValue = (kind: NoiseKind) => `k:${kind}`;

export const unfoldValue = (owner: string, row: string) => `c:${owner}\0${row}`;

const unfoldData = (owner: string, rows: readonly Unfold[]): TreeItemData[] => rows.map(row => {
  const item: TreeItemData = { value: unfoldValue(owner, row.value), label: row.name };

  if (row.children.length > 0) item.children = unfoldData(owner, row.children);

  return item;
});

const flatten = (rows: readonly Unfold[], open: (row: Unfold) => boolean, depth = 0): { row: Unfold; depth: number }[] => rows.flatMap(row => [{ row, depth }, ...open(row) ? flatten(row.children, open, depth + 1) : []]);

const foldable = (rows: readonly Unfold[]): Unfold[] => rows.flatMap(row => [...row.children.length > 0 ? [row] : [], ...foldable(row.children)]);

const treeItems = (grouped: Grouped, unfolded: (module: ModuleGroup) => readonly Unfold[]): TreeItemData[] => [
  ...grouped.modules.map(module => ({ value: moduleKey(module.name), label: module.name, children: [...unfoldData(moduleKey(module.name), unfolded(module)), ...module.files.map(file => ({ value: fileValue(moduleKey(module.name), file.path), label: file.path }))] })),
  ...grouped.noise.map(noise => ({ value: kindValue(noise.kind), label: noiseName[noise.kind], children: noise.files.map(file => ({ value: noiseKey(file.path), label: file.path })) })),
];

const rowItem = (value: string | undefined, modules: readonly ModuleGroup[]) => {
  if (value === undefined) return undefined;

  const target = modules.map(groupTarget).find(each => moduleKey(each.name) === value);

  return target && { item: { kind: target.kind, name: target.name }, pane: value };
};

export const noteOnRow = (value: string | undefined, modules: readonly ModuleGroup[], opened: string | undefined, keys: { noteItem: (item: { kind: "module"; name: string }) => void } | undefined) => {
  const row = rowItem(value, modules);

  if (row !== undefined && row.pane === opened) keys?.noteItem(row.item);
};

const focusedValue = (): string | undefined => {
  const row = document.activeElement instanceof Element ? document.activeElement.closest<HTMLElement>(".changes-tree [data-row]") : null;
  const { row: kind, key, path } = row?.dataset ?? {};

  return kind === "file" && path !== undefined && key !== undefined && !key.startsWith("n:") ? fileValue(key, path) : key;
};

export const ChangedTree = (props: { grouped: Grouped; lens: Lens; finding: boolean; selected: string | undefined; onChoose: (key: string, file?: string) => void; onEdit: (path: string) => void; onDot: (key: string) => void; itemNotes: readonly ItemNote[]; repeats?: ReadonlyMap<string, number> | undefined; sources?: ReadonlyMap<string, readonly (readonly [string, number])[]> | undefined; unfolded?: ((module: ModuleGroup) => readonly Unfold[]) | undefined; states?: ((module: ModuleGroup) => JSX.Element) | undefined; onAim?: ((aim: Aim) => void) | undefined; controls?: (controls: { focus: (key: string) => void; focused: () => string | undefined }) => void }) => {
  const controller = createTreeController();
  const [expanded, setExpanded] = createSignal<string[]>([]);
  const [folded, setFolded] = createSignal<string[]>([]);

  const unfoldOf = (module: ModuleGroup) => props.selected === moduleKey(module.name) ? props.unfolded?.(module) ?? [] : [];
  const unfoldedRows = createMemo(() => props.grouped.modules.map(module => [moduleKey(module.name), unfoldOf(module)] as const).filter(([, rows]) => rows.length > 0));
  const open = (value: string) => props.finding || expanded().includes(value) || unfoldedRows().some(([key]) => key === value);
  const callOpen = (owner: string, row: Unfold) => !folded().includes(unfoldValue(owner, row.value));
  const items = createMemo(() => treeItems(props.grouped, unfoldOf));
  const opened = () => [...props.finding ? items().map(item => item.value) : expanded(), ...unfoldedRows().flatMap(([owner, rows]) => [owner, ...foldable(rows).filter(row => callOpen(owner, row)).map(row => unfoldValue(owner, row.value))])];
  const aims = createMemo(() => new Map(unfoldedRows().flatMap(([owner, rows]) => flatten(rows, () => true).map(({ row }) => [unfoldValue(owner, row.value), row.aim] as const))));

  const repeatsOf = (key: string) => props.repeats?.get(key.slice(2)) ?? 0;

  const sourcesOf = (key: string) => props.sources?.get(key.slice(2)) ?? [];

  const countWords = (key: string | undefined) => key === undefined ? [] : (repeatsOf(key) > 0 ? [copy.repeatsCount(repeatsOf(key))] : []).concat(sourcesOf(key).map(([name, count]) => copy.fromSource(count, name)));

  const notesOf = (item: ModuleGroup) => countFor(props.itemNotes, item);

  const label = (text: string, key?: string, item?: ModuleGroup) => [item !== undefined && notesOf(item) > 0 ? copy.noteCount(notesOf(item)) : "", ...countWords(key)].filter(Boolean).reduce(copy.rowLabel, text);

  const longest = createMemo(() => Math.max(1, ...props.grouped.modules.map(module => module.added + module.removed)));

  const share = (lines: number) => lines === 0 ? 0 : Math.max(3, lines / longest() * 100);

  const shared = createMemo(() => {
    const seen = new Map<string, number>();

    for (const module of props.grouped.modules) seen.set(leafOf(module), (seen.get(leafOf(module)) ?? 0) + 1);

    return new Set([...seen].flatMap(([leaf, count]) => count > 1 ? [leaf] : []));
  });

  const signalOf = (module: ModuleGroup): { signal: DotSignal; words: string } | undefined => {
    const key = moduleKey(module.name);

    const ranked: [number, DotSignal, (count: number) => string][] = [[repeatsOf(key), "repeat", copy.repeatsCount], [notesOf(module), "note", copy.noteCount]];

    const found = ranked.find(([count]) => count > 0);

    return found && { signal: found[1], words: found[2](found[0]) };
  };

  const owners = createMemo(() => new Map(props.grouped.modules.flatMap(module => module.files.map(file => [fileValue(moduleKey(module.name), file.path), { owner: moduleKey(module.name), path: file.path }] as const))));

  const choose = (value: string | null) => {
    if (value === null || value.startsWith("c:")) return;

    const owner = owners().get(value);

    if (owner !== undefined) props.onChoose(owner.owner, owner.path);
    else if (value.startsWith("m:")) props.onChoose(value);
    else if (value.startsWith("n:")) props.onChoose(value, value.slice(2));
  };

  createEffect(() => props.controls, controls => controls?.({ focus: key => { if (key !== OVERVIEW) controller.focus(key); }, focused: focusedValue }));

  onSettled(() => { if (props.selected && props.selected !== OVERVIEW) controller.focus(props.selected); });

  const sharedFiles = createMemo(() => {
    const seen = new Map<string, number>();
    const shown = [...props.grouped.modules.filter(module => open(moduleKey(module.name))).flatMap(module => module.files), ...props.grouped.noise.filter(noise => open(kindValue(noise.kind))).flatMap(noise => noise.files)];

    for (const file of shown) seen.set(fileName(file.path), (seen.get(fileName(file.path)) ?? 0) + 1);

    return new Set([...seen].flatMap(([name, count]) => count > 1 ? [name] : []));
  });

  const File = (each: { file: ChangedFile; value: string; key: string; owner: string; noise?: true }) => <TreeItem value={each.value} class={each.noise ? "changes-row changes-noise row-wash" : "changes-row row-wash"} data-row="file" data-key={each.key} data-owner={each.owner} data-path={each.file.path} aria-label={copy.rowLabel(`${fileFolder(each.file.path, sharedFiles()) ?? ""}${fileName(each.file.path)}`, statusText[each.file.status])}
    onDblClick={() => props.onEdit(each.file.path)} onKeyDown={event => { if (event.key === "Enter") props.onEdit(each.file.path); }}>
    <Show when={fileFolder(each.file.path, sharedFiles())}>{folder => <span class="changes-row-folder">{folder()}</span>}</Show>
    <Name text={fileName(each.file.path)} />
    <Show when={isNew(each.file.status)}><span class="changes-row-status">{statusText[each.file.status]}</span></Show>
    <Show when={each.file.counts}>{counts => <Counts added={counts().added} removed={counts().removed} />}</Show>
  </TreeItem>;

  const aim = (value: string) => {
    const at = aims().get(value);

    if (at) props.onAim?.(at);
  };

  const Call = (each: { row: Unfold; depth: number; owner: string }) => {
    const value = () => unfoldValue(each.owner, each.row.value);

    return <TreeItem value={value()} class="changes-row row-wash" data-row="call" data-key={each.owner} style={{ "--flow-depth": each.depth }} aria-label={each.row.words}
      onClick={() => aim(value())} onKeyDown={event => { if (event.key === "Enter") aim(value()); }}>
      <Name text={each.row.name} />
      <Show when={each.row.mark}>{mark => <span class="changes-row-status" data-mark={mark()} aria-hidden="true">{mark()}</span>}</Show>
    </TreeItem>;
  };

  return <AppTree class="changes-tree" aria-label={copy.lenses[props.lens]} items={items()} controller={controller} activation="automatic" expanded={opened()} onExpandedChange={next => {
    setFolded(unfoldedRows().flatMap(([owner, rows]) => foldable(rows).map(row => unfoldValue(owner, row.value))).filter(value => !next.includes(value)));

    if (!props.finding) setExpanded(next.filter(value => !value.startsWith("c:") && (expanded().includes(value) || !unfoldedRows().some(([key]) => key === value))));
  }} value={props.selected === OVERVIEW ? null : props.selected ?? null} onValueChange={choose}>
    <For each={props.grouped.modules} keyed={each => each.name}>{module => <>
      <TreeItem value={moduleKey(module().name)} class="changes-row row-wash" data-row="module" data-key={moduleKey(module().name)} data-open={props.selected === moduleKey(module().name) ? "true" : undefined} aria-label={label(copy.rowLabel(copy.rowLabel(module().name, copy.filesCount(module().total)), module().counted ? `${copy.addedLines(module().added)} ${copy.removedLines(module().removed)}` : ""), moduleKey(module().name), module())}>
        <span class="changes-row-text">
          <Show when={folderOf(module(), shared())}>{folder => <span class="changes-row-folder">{folder()}</span>}</Show>
          <Name text={leafOf(module())} />
          <Show when={props.selected === moduleKey(module().name) && module().counted}><Counts added={module().added} removed={module().removed} /></Show>
        </span>
        <span class="changes-row-bar" aria-hidden="true">
          <Show when={module().counted}><span class="changes-row-added" style={{ "inline-size": `${share(module().added)}%` }} /><span class="changes-row-removed" style={{ "inline-size": `${share(module().removed)}%` }} /></Show>
        </span>
        <span class="changes-row-slot" onClick={event => { if (signalOf(module()) === undefined || (event.target instanceof Element && event.target.closest(".ink-tip"))) return; event.stopPropagation(); props.onDot(moduleKey(module().name)); }}>
          <Show when={signalOf(module())}>{found => <SignalMark signal={found().signal} words={found().words} />}</Show>
        </span>
      </TreeItem>
      <Show when={props.selected === moduleKey(module().name)}>
        {props.states?.(module())}
        <For each={flatten(unfoldOf(module()), row => callOpen(moduleKey(module().name), row))}>{({ row, depth }) => <Call row={row} depth={depth} owner={moduleKey(module().name)} />}</For>
      </Show>
      <Show when={open(moduleKey(module().name))}>
        <For each={module().files}>{file => <File file={file} value={fileValue(moduleKey(module().name), file.path)} key={moduleKey(module().name)} owner={moduleKey(module().name)} />}</For>
      </Show>
    </>}</For>
    <For each={props.grouped.noise}>{noise => <>
      <TreeItem value={kindValue(noise.kind)} class="changes-row changes-noise row-wash row-wash-inert" data-row="noise" data-key={kindValue(noise.kind)} aria-label={label(copy.noiseRow(noiseName[noise.kind], noise.total))}>
        <Name text={copy.noiseRow(noiseName[noise.kind], noise.total)} />
      </TreeItem>
      <Show when={open(kindValue(noise.kind))}>
        <For each={noise.files}>{file => <File file={file} value={noiseKey(file.path)} key={noiseKey(file.path)} owner={kindValue(noise.kind)} noise />}</For>
      </Show>
    </>}</For>
  </AppTree>;
};
