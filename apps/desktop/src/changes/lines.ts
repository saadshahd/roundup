import type { FileDiffMetadata } from "@pierre/diffs";
import type { FileComparison } from "@contracts/agent/FileComparison";

export type ChangeStart = { side: "old" | "new"; at: { old: number; new: number } };

export const changeStarts = (diff: FileDiffMetadata): ChangeStart[] => diff.hunks.flatMap(hunk => hunk.hunkContent.flatMap(block => block.type === "change"
  ? [{ side: block.deletions > 0 ? "old" as const : "new" as const, at: { old: block.deletionLineIndex + 1, new: block.additionLineIndex + 1 } }]
  : []));

export const changeAt = (starts: readonly ChangeStart[], selection: { side: "old" | "new"; start: number }): number => starts.findLastIndex(each => each.at[selection.side] <= selection.start);

export type LineSelection = { side: "old" | "new"; start: number; end: number };

export type Place = { revision: string; scroll: number; selection: LineSelection };

export type Places = { get: (path: string) => Place | undefined; set: (path: string, place: Place) => void };

export const placeOf = (places: Places | undefined, path: string, revision: string, first: LineSelection): Place => {
  const kept = places?.get(path);

  return kept?.revision === revision ? kept : { revision, scroll: 0, selection: first };
};

export const sideName = (side: "old" | "new"): "deletions" | "additions" => side === "old" ? "deletions" : "additions";

export type Fold = { index: number; step: "up" | "down" | "both"; old: [number, number]; new: [number, number] };

const after = (start: number, count: number) => start + (count === 0 ? 0 : count - 1) + 1;

export const foldsOf = (diff: FileDiffMetadata): Fold[] => {
  const last = diff.hunks.at(-1);

  const leading = diff.hunks.map((hunk, index): Fold => {
    const to = { old: hunk.deletionStart + (hunk.deletionCount === 0 ? 1 : 0), new: hunk.additionStart + (hunk.additionCount === 0 ? 1 : 0) };

    return { index, step: index === 0 ? "down" : "both", old: [to.old - hunk.collapsedBefore, to.old], new: [to.new - hunk.collapsedBefore, to.new] };
  });

  if (!last) return leading;
  const from = { old: after(last.deletionStart, last.deletionCount), new: after(last.additionStart, last.additionCount) };
  const rest = diff.additionLines.length - from.new + 1;

  return rest > 0 ? [...leading, { index: diff.hunks.length, step: "up", old: [from.old, from.old + rest], new: [from.new, from.new + rest] }] : leading;
};

export const nearestFold = (folds: readonly Fold[], selection: { side: "old" | "new"; start: number }, hidden: (fold: Fold) => boolean): Fold | undefined => {
  const open = folds.filter(hidden);

  return open.find(fold => fold[selection.side][1] > selection.start) ?? open.at(-1);
};

export const revealerOf = (
  view: { isLineRenderable: (line: number) => boolean; expandHunk: (index: number, step: Fold["step"]) => void },
  diff: FileDiffMetadata,
  selection: () => { side: "old" | "new"; start: number },
): () => void => {
  const folds = foldsOf(diff);
  const hides = (fold: Fold) => Array.from({ length: fold.new[1] - fold.new[0] }, (_, offset) => fold.new[0] + offset).some(line => !view.isLineRenderable(line));

  return () => {
    const fold = nearestFold(folds, selection(), hides);

    if (fold) view.expandHunk(fold.index, fold.step);
  };
};

export const sourceAt = (value: FileComparison, note: LineSelection) => {
  const content = value[note.side];

  if (content.kind !== "text") return undefined;
  const lines = content.text.split("\n");

  if (lines.at(-1) === "") lines.pop();

  return lines.slice(note.start - 1, note.end).join("\n");
};
