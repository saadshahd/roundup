import type { DiffLineAnnotation, VirtualizedFileDiff } from "@pierre/diffs";
import type { FileComparison } from "@contracts/agent/FileComparison";
import type { Spot } from "@contracts/agent/Spot";
import { layoutRested } from "../resize/motion";
import { copy } from "./copy";
import { revisionOfSide, sameRevisions } from "./fileState";
import { sideName, sourceAt } from "./lines";
import { hunkFunction } from "./modules";
import type { LineSelection } from "./lines";
import type { LineNote } from "./notes";
import diffStyles from "./diff.styles.css?inline";

export type Composer = { composing: true; side: "old" | "new"; start: number; end: number; replacing?: number | undefined };

export type Spotted = { spotting: true; side: "new"; start: number; end: number; spot: Spot };

export type Annotated = LineNote | Composer | Spotted;

export const isMark = (metadata: Annotated): metadata is Spotted => "spotting" in metadata;

export type Noted = { side: "old" | "new"; start: number; end: number; focused: boolean };

const ofPart = (note: LineNote, value: FileComparison, part: boolean) => !part || revisionOfSide(note.comparison.old) === revisionOfSide(value.old);

export const outdated = (note: LineNote, value: FileComparison | undefined, part = false) => note.sent !== undefined && value !== undefined && ofPart(note, value, part) && !sameRevisions(note.comparison, value) && sourceAt(value, note) !== note.source;

const shown = (note: LineNote, value: FileComparison, part: boolean) => sameRevisions(note.comparison, value) || (note.sent !== undefined && note.comparison.newPath === value.newPath && ofPart(note, value, part) && !outdated(note, value, part));

export const lineAnnotations = (value: FileComparison | undefined, notes: readonly LineNote[], composer?: Composer, spots: readonly Spotted[] = [], part = false): DiffLineAnnotation<Annotated>[] => [
  ...(composer ? [{ side: sideName(composer.side), lineNumber: composer.end, metadata: composer }] : []),
  ...notes.flatMap((note): DiffLineAnnotation<LineNote>[] => value && shown(note, value, part) && note.id !== composer?.replacing ? [{ side: sideName(note.side), lineNumber: note.end, metadata: note }] : []),
  ...spots.map((spot): DiffLineAnnotation<Spotted> => ({ side: sideName(spot.side), lineNumber: spot.end, metadata: spot })),
];

const annotating = new WeakSet<object>();

export const annotate = (view: VirtualizedFileDiff<Annotated>, lines: readonly DiffLineAnnotation<Annotated>[], at: LineSelection | undefined) => {
  if (lines.length > 0 || annotating.has(view)) view.render({ lineAnnotations: [...lines] });

  if (lines.length > 0) annotating.add(view);

  for (const { side, lineNumber, metadata } of lines) if (side === "additions") { view.revealLine(metadata.start); view.revealLine(lineNumber); }

  if (at) view.setSelectedLines({ side: sideName(at.side), start: at.start, end: at.end });
};

export const gatheredNotes = (value: FileComparison | undefined, notes: readonly LineNote[], part = false) => value ? notes.filter(note => note.comparison.newPath === value.newPath && ofPart(note, value, part) && !shown(note, value, part)) : [];

const diffLook = (value: FileComparison, dark: boolean) => {
  const plain = value.status === "deleted";

  return { theme: dark ? "github-dark-default" : "github-light", diffIndicators: plain ? "none" : "classic", disableBackground: plain } as const;
};

let library: Promise<typeof import("@pierre/diffs")> | undefined;

export const diffsLoaded = () => library !== undefined;

export const yielded = () => new Promise(resolve => setTimeout(resolve));

export const renderedApart = async (drawn: NonNullable<Awaited<ReturnType<typeof drawDiff>>>, shared: Shared | undefined, current: () => boolean) => {
  drawn.view.render({ fileContainer: drawn.container, fileDiff: drawn.fileDiff });

  await yielded();

  if (current()) return true;
  drawn.view.cleanUp();

  if (!shared) drawn.virtualizer.cleanUp();
  drawn.container.remove();

  return false;
};

type PatchFile = { name: string; contents: string };

const MAX_EDITS = 2000;

const lineEditFloor = (old: string, next: string) => {
  const lines = (text: string) => text === "" ? [] : text.replace(/\n$/, "").split("\n");
  const before = lines(old);
  const after = lines(next);
  const left = new Map<string, number>();

  for (const line of before) left.set(line, (left.get(line) ?? 0) + 1);
  let shared = 0;

  for (const line of after) {
    const count = left.get(line) ?? 0;

    if (count > 0) { shared += 1; left.set(line, count - 1); }
  }

  return before.length + after.length - 2 * shared;
};

const patchOf = async (oldFile: PatchFile, newFile: PatchFile, { createTwoFilesPatch, structuredPatch, formatPatch }: Pick<typeof import("diff"), "createTwoFilesPatch" | "structuredPatch" | "formatPatch">) => {
  const patch = lineEditFloor(oldFile.contents, newFile.contents) > MAX_EDITS ? undefined : createTwoFilesPatch(oldFile.name, newFile.name, oldFile.contents, newFile.contents, undefined, undefined, { timeout: 100, maxEditLength: MAX_EDITS });

  if (patch !== undefined) return { patch, coarse: false };

  await yielded();
  const removed = structuredPatch(oldFile.name, newFile.name, oldFile.contents, "");

  await yielded();
  const added = structuredPatch(oldFile.name, newFile.name, "", newFile.contents);

  await yielded();
  const before = removed.hunks[0];
  const after = added.hunks[0];

  return { coarse: true, patch: formatPatch({ ...removed, hunks: [{
    oldStart: before?.oldStart ?? 0, oldLines: before?.oldLines ?? 0,
    newStart: after?.newStart ?? 0, newLines: after?.newLines ?? 0,
    lines: [...(before?.lines ?? []), ...(after?.lines ?? [])],
  }] }) };
};


export type Shared = { scroller: HTMLElement | undefined; virtualizer?: InstanceType<typeof import("@pierre/diffs").Virtualizer> | undefined };

const withFunctions = (patch: string, old: string) => {
  const lines = old.split("\n");

  return patch.replace(/^@@ -(\d+)(?:,\d+)? \+\d+(?:,\d+)? @@$/gm, (header, start: string) => {
    const name = hunkFunction(lines, Number(start));

    return name === undefined ? header : `${header} ${name}`;
  });
};

const nameHunks = (node: HTMLElement, functions: readonly (string | undefined)[]) => {
  for (const content of node.shadowRoot?.querySelectorAll<HTMLElement>("[data-gutter] [data-separator=line-info][data-expand-index] [data-separator-content]") ?? []) {
    const name = functions[Number(content.closest<HTMLElement>("[data-separator]")?.dataset.expandIndex)];

    if (!name || content.querySelector("[data-hunk-function]")) continue;
    const span = document.createElement("span");

    span.dataset.hunkFunction = "";
    span.textContent = name;
    content.append(span);
  }
};

type Hooks = {
  shared?: Shared | undefined;
  current: () => boolean;
  selection: () => LineSelection;
  pick: (range: LineSelection) => void;
  note: (range: LineSelection) => void;
  annotation: (metadata: Annotated) => HTMLElement;
  dark: boolean;
};

const inLineOrder = (range: { side?: "deletions" | "additions"; start: number; end: number }): LineSelection => ({ side: range.side === "deletions" ? "old" : "new", start: Math.min(range.start, range.end), end: Math.max(range.start, range.end) });

export type Stamped = { noted: readonly Noted[]; spot: readonly Span[] };

type Span = { start: number; end: number };

export type Drawn = { stamp: (stamped: Partial<Stamped>) => void; view: VirtualizedFileDiff<Annotated>; virtualizer: InstanceType<typeof import("@pierre/diffs").Virtualizer>; container: HTMLElement; fileDiff: NonNullable<ReturnType<typeof import("@pierre/diffs").processFile>>; coarse: boolean };

const sharedVirtualizer = (shared: Shared | undefined, Virtualizer: typeof import("@pierre/diffs").Virtualizer) => {
  if (!shared?.scroller) return undefined;

  if (!shared.virtualizer) {
    shared.virtualizer = new Virtualizer();
    shared.virtualizer.setup(shared.scroller);
  }

  return shared.virtualizer;
};

export const drawDiff = async (value: FileComparison, mount: HTMLElement, hooks: Hooks): Promise<Drawn | undefined> => {
  await layoutRested();

  if (!hooks.current()) return undefined;

  const { VirtualizedFileDiff, Virtualizer, processFile, preloadHighlighter, getFiletypeFromFileName } = await (library ??= import("@pierre/diffs").then(module => {
    module.registerCustomTheme("github-light", () => import("@pierre/highlights/themes/github-light"), "zed");
    module.registerCustomTheme("github-dark-default", () => import("@pierre/highlights/themes/github-dark-default"), "zed");
    module.setCustomExtension("blood", "rust");
    module.setCustomExtension("rt", "rust");

    return module;
  }));

  const { createTwoFilesPatch, structuredPatch, formatPatch } = await import("diff");

  if (!hooks.current()) return undefined;

  const look = diffLook(value, hooks.dark);
  const oldFile = { name: value.oldPath, contents: value.old.kind === "text" ? value.old.text : "" };
  const newFile = { name: value.newPath, contents: value.new.kind === "text" ? value.new.text : "" };
  await yielded();

  if (!hooks.current()) return undefined;

  const made = await patchOf(oldFile, newFile, { createTwoFilesPatch, structuredPatch, formatPatch });
  const { coarse } = made;

  await yielded();
  const patch = withFunctions(made.patch, oldFile.contents);

  const container = document.createElement("diffs-container");
  mount.append(container);
  const virtualizer = sharedVirtualizer(hooks.shared, Virtualizer) ?? new Virtualizer();

  let stamped: Stamped = { noted: [], spot: [] };

  let functions: readonly (string | undefined)[] = [];

  const restamp = (node: HTMLElement) => {
    nameHunks(node, functions);

    for (const line of node.shadowRoot?.querySelectorAll<HTMLElement>("[data-line]") ?? []) {
      const side = line.getAttribute("data-line-type") === "change-deletion" ? "old" : "new";
      const number = Number(line.getAttribute("data-line"));
      const hit = stamped.noted.filter(range => range.side === side && range.start <= number && number <= range.end);

      line.toggleAttribute("data-noted", hit.length > 0);
      line.toggleAttribute("data-focused", hit.some(range => range.focused));
      line.toggleAttribute("data-spot", side === "new" && stamped.spot.some(span => span.start <= number && number <= span.end));
    }
  };

  const view = new VirtualizedFileDiff<Annotated>({
    onLineNumberClick: ({ lineNumber, annotationSide, event }) => {
      const side = annotationSide === "deletions" ? "old" : "new";
      const old = hooks.selection();
      const extend = event.shiftKey && old.side === side;
      const range: LineSelection = { side, start: extend ? Math.min(old.start, lineNumber) : lineNumber, end: extend ? Math.max(old.start, lineNumber) : lineNumber };

      view.setSelectedLines({ side: annotationSide, start: range.start, end: range.end });
      hooks.pick(range);
    },
    enableGutterUtility: true,
    enableLineSelection: true,
    onGutterUtilityClick: range => {
      const picked = inLineOrder(range);

      view.setSelectedLines({ side: range.side ?? "additions", start: picked.start, end: picked.end });
      hooks.pick(picked);
      hooks.note(picked);
    },
    onLineSelectionEnd: range => {
      if (!range || range.start === range.end) return;
      const picked = inLineOrder(range);

      hooks.pick(picked);
      hooks.note(picked);
    },
    renderAnnotation: ({ metadata }) => hooks.annotation(metadata),
    onPostRender: node => restamp(node),
    ...look, lineDiffType: coarse ? "none" : "word-alt", overflow: "wrap", preferredHighlighter: "highlights", diffStyle: "unified", disableFileHeader: true, unsafeCSS: diffStyles }, virtualizer, { lineHeight: parseFloat(getComputedStyle(mount).getPropertyValue("--space-5")) || 24 });

  await yielded();

  if (!hooks.current()) return undefined;

  const fileDiff = processFile(patch, { oldFile, newFile, throwOnError: true });

  if (!fileDiff) throw new Error(copy.comparisonRenderFailed);

  functions = fileDiff.hunks.map(hunk => hunk.hunkContext);

  await yielded();

  if (!hooks.current()) return undefined;

  await preloadHighlighter({ themes: [look.theme], langs: [...new Set([oldFile.name, newFile.name].map(getFiletypeFromFileName))], preferredHighlighter: "highlights" });

  await yielded();

  return hooks.current() ? { stamp: spans => { stamped = { ...stamped, ...spans }; restamp(container); }, view, virtualizer, container, fileDiff, coarse } : undefined;
};
