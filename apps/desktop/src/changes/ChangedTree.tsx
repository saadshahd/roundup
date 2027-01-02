import { createEffect, createMemo, createSignal, For, onSettled, Show, untrack } from "solid-js";
import { Dynamic } from "@solidjs/web";
import Copy from "@lucide/solid/icons/copy";
import MessageSquare from "@lucide/solid/icons/message-square";
import { createTreeController, TreeItem, type TreeItemData } from "@ui-sdk/solid/tree";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import { AppTree } from "../ui/TreeView";
import { copy } from "./copy";
import { groupKey, isQuiet, type Grouped, type ModuleGroup } from "./modules";
import { lastDirectory, shortNames, type ShortName } from "./names";
import { isNew, statusText } from "./paths";
import { Tip } from "../ui/Tip";
import { countFor, groupTarget } from "./itemNotes";
import type { ItemNote } from "./notes";

export const Counts = (props: { added: number; removed: number }) => <span class="change-counts">
  <Show when={props.added > 0}><span class="change-added">{copy.addedLines(props.added)}</span></Show>
  <Show when={props.removed > 0}><span class="change-removed">{copy.removedLines(props.removed)}</span></Show>
</span>;

export const PathWords = (props: { path: ShortName; deleted?: boolean | undefined }) => {
  const cut = () => props.path.folder.lastIndexOf("/", props.path.folder.length - 2) + 1;

  return <span class="path-words">
    <Show when={cut() > 0}><span class="path-start">{props.path.folder.slice(0, cut() - 1)}</span></Show>
    <Show when={props.path.folder !== ""}><span class="path-end">{props.path.folder.slice(Math.max(cut() - 1, 0))}</span></Show>
    <span class="path-name" data-deleted={props.deleted ? "true" : undefined}>{props.path.name}</span>
  </span>;
};

const signalIcons = { repeat: Copy, note: MessageSquare } as const;

type Signal = { signal: keyof typeof signalIcons; words: string };

const SignalMark = (props: Signal & { open: () => void }) => <Tip kind="changing" text={props.words}>{trigger => <button {...trigger({ onClick: (event: MouseEvent) => { event.stopPropagation(); props.open(); } })} type="button" tabindex="-1" class="changes-row-icon" data-signal={props.signal} aria-label={props.words}><Dynamic component={signalIcons[props.signal]} aria-hidden="true" /></button>}</Tip>;

export const fileValue = (owner: string, path: string) => `f:${owner}\0${path}`;

const FEW = 60;

const solo = (group: ModuleGroup) => group.kind === "module" && group.total === 1 ? group.files[0] : undefined;

const focusedValue = (): string | undefined => document.activeElement instanceof Element ? document.activeElement.closest<HTMLElement>(".changes-tree [data-row]")?.dataset.value : undefined;

export const noteOnRow = (value: string | undefined, grouped: Grouped, opened: string | undefined, keys: { noteItem: (item: { kind: "module"; name: string }) => void } | undefined) => {
  const group = grouped.find(each => groupKey(each) === value && each.kind === "module");

  if (group && value === opened) keys?.noteItem({ kind: "module", name: groupTarget(group).name });
};

export const ChangedTree = (props: { grouped: Grouped; finding: boolean; selected: string | undefined; current: string | undefined; onChoose: (key: string, file?: string, read?: boolean) => void; onEdit: (path: string) => void; onDot: (key: string) => void; itemNotes: readonly ItemNote[]; repeats?: ReadonlyMap<string, number> | undefined; sources?: ReadonlyMap<string, readonly (readonly [string, number])[]> | undefined; agents?: ((file: ChangedFile) => string) | undefined; controls?: (controls: { focus: (key: string, path?: string) => void; focused: () => string | undefined; unfolded: (key: string) => boolean }) => void }) => {
  const controller = createTreeController();
  const [chosen, setChosen] = createSignal<ReadonlyMap<string, boolean>>(new Map());

  const few = createMemo(() => props.grouped.reduce((sum, group) => sum + (isQuiet(group.kind) ? 0 : group.total), 0) <= FEW);
  const starts = (group: ModuleGroup) => !isQuiet(group.kind) && (few() || groupKey(group) === props.selected);
  const nested = (group: ModuleGroup) => solo(group) === undefined;
  const open = (group: ModuleGroup) => nested(group) && (props.finding || (chosen().get(groupKey(group)) ?? starts(group)));

  const keepOpen = (keys: readonly (readonly [string, boolean])[]) => setChosen(before => keys.every(([key, on]) => before.get(key) === on) ? before : new Map([...before, ...keys]));

  createEffect(() => props.grouped.find(group => groupKey(group) === props.selected), group => {
    if (group && !isQuiet(group.kind) && !untrack(chosen).has(groupKey(group))) keepOpen([[groupKey(group), true]]);
  });

  const items = createMemo((): TreeItemData[] => props.grouped.map(group => ({ value: groupKey(group), label: group.name, children: nested(group) ? group.files.map(file => ({ value: fileValue(groupKey(group), file.path), label: file.path })) : [] })));

  const expanded = createMemo(() => props.grouped.filter(open).map(groupKey));

  const groupNames = createMemo(() => shortNames(props.grouped.filter(group => group.kind === "module").map(group => solo(group)?.path ?? group.name)));
  const fileNames = createMemo(() => new Map(props.grouped.flatMap(group => [...shortNames(group.files.map(file => file.path))])));

  const nameOf = (group: ModuleGroup): ShortName => {
    const file = solo(group);
    const short = groupNames().get(file?.path ?? group.name) ?? { folder: "", name: group.name };

    return file && short.folder === "" ? lastDirectory(file.path) : short;
  };

  const wordsOf = (key: string, group: ModuleGroup) => [
    countFor(props.itemNotes, group) > 0 ? copy.noteCount(countFor(props.itemNotes, group)) : "",
    (props.repeats?.get(key) ?? 0) > 0 ? copy.repeatsCount(props.repeats?.get(key) ?? 0) : "",
    ...(props.sources?.get(key) ?? []).map(([name, count]) => copy.fromSource(count, name)),
  ].filter(Boolean);

  const signalOf = (key: string, group: ModuleGroup): Signal | undefined => {
    const repeats = props.repeats?.get(key) ?? 0;
    const notes = countFor(props.itemNotes, group);

    return repeats > 0 ? { signal: "repeat", words: copy.repeatsCount(repeats) } : notes > 0 ? { signal: "note", words: copy.noteCount(notes) } : undefined;
  };

  const owners = createMemo(() => new Map(props.grouped.flatMap(group => group.files.map(file => [fileValue(groupKey(group), file.path), { key: groupKey(group), path: file.path }] as const))));

  const value = () => {
    const group = props.grouped.find(each => groupKey(each) === props.selected);

    return group && props.current !== undefined && open(group) && group.files.some(file => file.path === props.current) ? fileValue(groupKey(group), props.current) : props.selected ?? null;
  };

  const choose = (next: string | null) => {
    if (next === null || next === value()) return;
    const file = owners().get(next);

    if (file) props.onChoose(file.key, file.path, true); else props.onChoose(next, next === props.selected ? props.grouped.find(group => groupKey(group) === next)?.files[0]?.path : undefined);
  };

  createEffect(() => props.controls, controls => controls?.({ focus: (key, path) => {
    const group = props.grouped.find(each => groupKey(each) === key);

    controller.focus(group && path !== undefined && open(group) ? fileValue(key, path) : key);
  }, focused: focusedValue, unfolded: key => expanded().includes(key) }));

  onSettled(() => { const at = value();

 if (at !== null) controller.focus(at); });

  let list: HTMLElement | undefined;

  createEffect(value, at => { if (at !== null) queueMicrotask(() => list?.querySelector(`[data-value="${CSS.escape(at)}"]`)?.scrollIntoView({ block: "nearest" })); });

  const edit = (file: ChangedFile | undefined) => { if (file) props.onEdit(file.path); };

  const Facts = (each: { file: ChangedFile }) => <>
    <Show when={isNew(each.file.status)}><span class="changes-row-status">{statusText[each.file.status]}</span></Show>
    <Show when={props.agents?.(each.file)}>{names => <span class="changes-row-agents">{names()}</span>}</Show>
    <Show when={each.file.counts}>{counts => <Counts added={counts().added} removed={counts().removed} />}</Show>
  </>;

  const File = (each: { file: ChangedFile; owner: string }) => <TreeItem value={fileValue(each.owner, each.file.path)} class="changes-row row-wash" data-row="file" data-value={fileValue(each.owner, each.file.path)} data-path={each.file.path} aria-label={[props.agents?.(each.file) ?? ""].filter(Boolean).reduce(copy.rowLabel, copy.rowLabel(each.file.path, statusText[each.file.status]))}
    onClick={() => { if (value() === fileValue(each.owner, each.file.path)) props.onChoose(each.owner, each.file.path, true); }} onDblClick={() => props.onEdit(each.file.path)} onKeyDown={event => { if (event.key === "Enter") props.onEdit(each.file.path); }}>
    <PathWords path={fileNames().get(each.file.path) ?? { folder: "", name: each.file.path }} deleted={each.file.status === "deleted"} />
    <Facts file={each.file} />
  </TreeItem>;

  return <div class="changes-list" ref={element => { list = element; }}><AppTree class="changes-tree" aria-label={copy.changes} items={items()} controller={controller} activation="automatic" expanded={expanded()} onExpandedChange={next => {
    if (props.finding) return;
    keepOpen(props.grouped.filter(group => nested(group) && next.includes(groupKey(group)) !== open(group)).map(group => [groupKey(group), !open(group)] as const));
  }} value={value()} onValueChange={choose}>
    <For each={props.grouped} keyed={groupKey}>{group => {
      const key = () => groupKey(group());

      return <>
        <TreeItem value={key()} class="changes-row row-wash" data-row={isQuiet(group().kind) ? "quiet" : solo(group()) ? "file" : "module"} data-value={key()} data-key={key()} data-path={solo(group())?.path} aria-label={[...wordsOf(key(), group()), ...[solo(group())].flatMap(file => file ? [props.agents?.(file) ?? ""] : []).filter(Boolean)].reduce(copy.rowLabel, copy.rowLabel(solo(group())?.path ?? group().name, copy.filesCount(group().total)))}
          onDblClick={() => edit(solo(group()))} onKeyDown={event => { if (event.key === "Enter") edit(solo(group())); }}>
          <Show when={group().kind === "module"} fallback={<><span class="path-words"><span class="path-name">{group().name}</span></span><span class="changes-row-files">{group().total}</span></>}>
            <PathWords path={nameOf(group())} deleted={solo(group())?.status === "deleted"} />
          </Show>
          <Show when={signalOf(key(), group())}>{found => <SignalMark signal={found().signal} words={found().words} open={() => props.onDot(key())} />}</Show>
          <Show when={solo(group())} fallback={<Show when={!open(group()) && group().counted}><Counts added={group().added} removed={group().removed} /></Show>}>{file => <Facts file={file()} />}</Show>
        </TreeItem>
        <Show when={open(group())}><For each={group().files}>{file => <File file={file} owner={key()} />}</For></Show>
      </>;
    }}</For>
  </AppTree></div>;
};
