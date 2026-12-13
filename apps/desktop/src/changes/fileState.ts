import { copy } from "./copy";
import type { FileComparison } from "@contracts/agent/FileComparison";
import type { CompareFileParams } from "@contracts/agent/CompareFileParams";
import type { CompareTarget } from "@contracts/agent/CompareTarget";
import type { OwnedGroupKey } from "@contracts/agent/OwnedGroupKey";
import type { LineSelection } from "./lines";
import { drawsLines, imageHidden, imageSides, imageSizes } from "./images";

export const compareParams = (id: string, path: string, to: CompareTarget, group: OwnedGroupKey | undefined): CompareFileParams => group ? { id, path, group } : { id, path, to };

const TOO_LARGE_LINES = 20000;

export type Hidden = "mode" | "large" | "whitespace";

const lineCount = (text: string) => text.split("\n").length;

const withoutSpace = (text: string) => text.replace(/\s+/g, "");

export const hiddenKind = (value: FileComparison | undefined, revealed: Hidden | undefined): Hidden | null => {
  if (value?.status == null || value.old.kind !== "text" || value.new.kind !== "text") return null;
  const { text: before } = value.old;
  const { text: after } = value.new;

  const reasons: [Hidden, () => boolean][] = [
    ["mode", () => before === after],
    ["large", () => Math.max(lineCount(before), lineCount(after)) > TOO_LARGE_LINES],
    ["whitespace", () => withoutSpace(before) === withoutSpace(after)],
  ];

  return reasons.find(([kind, applies]) => revealed !== kind && applies())?.[0] ?? null;
};

const HIDDEN_NOTICE = { mode: copy.modeOnly, whitespace: copy.noDifference, large: copy.tooLarge } as const;

type NoticeInput = {
  value: FileComparison | undefined;
  hidden: Hidden | null;
  loading: boolean;
  slow: boolean;
  failed: boolean;
  coarse: boolean;
  path: string;
};

export const selectedNotice = ({ side, start, end }: LineSelection) => copy.selectedLines(side, start === end ? `${start}` : `${start}–${end}`, start === end);

export const noticeFor = (input: NoticeInput): string | null => {
  const { value } = input;

  if (input.loading && input.slow) return copy.loadingFile(input.path);

  if (!value) return input.loading || input.failed ? null : copy.diffNotLoaded;

  if (value.status === null) return copy.noDifference;

  if (input.hidden) return HIDDEN_NOTICE[input.hidden];

  if (imageSides(value)) {
    const image = imageHidden(value);

    return image === "mode" ? copy.modeOnly : image === "large" ? copy.withSizes(copy.tooLarge, imageSizes(value)) : null;
  }

  if (!drawsLines(value)) return copy.binaryDiff;

  return input.coarse ? copy.replacementDiff : null;
};

export const sameRead = (previous: FileComparison, next: FileComparison) => previous.base === next.base && previous.oldPath === next.oldPath && previous.newPath === next.newPath
  && previous.status === next.status && previous.old.kind === next.old.kind && previous.new.kind === next.new.kind && sameRevisions(previous, next);

export const firstLine = (value: FileComparison): LineSelection => ({ side: value.new.kind === "absent" ? "old" : "new", start: 1, end: 1 });

export const revisionOf = (value: FileComparison) => [value.base, value.old.revision, value.new.revision].join(" ");

export const sameRevisions = (left: FileComparison, right: FileComparison) => left.oldPath === right.oldPath && left.newPath === right.newPath && left.base === right.base
  && left.old.revision === right.old.revision && left.new.revision === right.new.revision;
