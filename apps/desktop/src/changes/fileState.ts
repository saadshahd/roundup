import { copy } from "./copy";
import type { FileComparison } from "@contracts/agent/FileComparison";
import type { CompareFileParams } from "@contracts/agent/CompareFileParams";
import type { CompareRecord } from "@contracts/agent/CompareRecord";
import type { CompareTarget } from "@contracts/agent/CompareTarget";
import type { OwnedGroupKey } from "@contracts/agent/OwnedGroupKey";
import type { LineSelection } from "./lines";
import { fileReadWhy } from "../app/refusalCopy";
import { drawsLines, imageHidden, imageSides, imageSizes } from "./images";

export const compareParams = (id: string, path: string, to: CompareTarget, group: OwnedGroupKey | undefined, from?: string | undefined, record?: CompareRecord | undefined): CompareFileParams => {
  if (record) return from ? { id, path, record, from } : { id, path, record };

  if (!group) return { id, path, to };
  const params: CompareFileParams = { id, path, group };

  if (from) params.from = from;

  return params;
};

const UNSHOWN = { nested: "nested_repository", permission: "no_permission", oversize: "too_large" } as const;

export const unshownWhy = (value: FileComparison | undefined) => {
  const side = value && [value.old, value.new].find(each => each.kind === "unshown");

  return side ? fileReadWhy(UNSHOWN[side.why], "") : null;
};

export const revisionOfSide = (side: FileComparison["old"]) => side.kind === "unshown" ? `unshown:${side.why}` : side.revision;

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

const imageNotice = (value: FileComparison) => {
  const image = imageHidden(value);

  return image === "mode" ? copy.modeOnly : image === "large" ? copy.withSizes(copy.tooLarge, imageSizes(value)) : null;
};

export const noticeFor = (input: NoticeInput): string | null => {
  const { value } = input;

  if (input.slow) return copy.loadingFile(input.path);

  if (!value) return input.loading || input.failed ? null : copy.diffNotLoaded;

  if (value.status === null) return copy.noDifference;

  if (input.hidden) return HIDDEN_NOTICE[input.hidden];

  if (imageSides(value)) return imageNotice(value);

  if (!drawsLines(value)) return copy.binaryDiff;

  return input.coarse ? copy.replacementDiff : null;
};

export const sameRead = (previous: FileComparison, next: FileComparison) => previous.base === next.base && previous.oldPath === next.oldPath && previous.newPath === next.newPath
  && previous.status === next.status && previous.old.kind === next.old.kind && previous.new.kind === next.new.kind && sameRevisions(previous, next);

export const firstLine = (value: FileComparison): LineSelection => ({ side: value.new.kind === "absent" ? "old" : "new", start: 1, end: 1 });

export const revisionOf = (value: FileComparison) => [value.base, revisionOfSide(value.old), revisionOfSide(value.new)].join(" ");

export const sameRevisions = (left: FileComparison, right: FileComparison) => left.oldPath === right.oldPath && left.newPath === right.newPath && left.base === right.base
  && revisionOfSide(left.old) === revisionOfSide(right.old) && revisionOfSide(left.new) === revisionOfSide(right.new);
