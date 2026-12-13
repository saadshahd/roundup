import { filesOf, isItem } from "./notes";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import type { Item, ItemNote, Note } from "./notes";
import type { ModuleGroup } from "./modules";

export type ItemTarget = {
  kind: Item["kind"];
  name: string;
  title: string;
  files: readonly ChangedFile[];
};

export const groupTarget = (group: ModuleGroup): ItemTarget => ({
  kind: "module",
  name: group.name,
  title: group.name,
  files: group.files,
});

export const sameItem = (
  left: Pick<Item, "kind" | "name">,
  right: Pick<Item, "kind" | "name">,
) => left.kind === right.kind && left.name === right.name;

export const itemOf = (target: ItemTarget): Item => ({
  kind: target.kind,
  name: target.name,
  title: target.title,
  blobs: Object.fromEntries(target.files.map((file) => [file.path, file.blob])),
});

export const itemNotes = (notes: readonly Note[]) => notes.filter(isItem);

export const outdatedItem = (note: ItemNote, files: readonly ChangedFile[]) =>
  note.sent !== undefined &&
  filesOf(note.item).some(
    (path) =>
      files.find((file) => file.path === path)?.blob !== note.item.blobs[path],
  );

export const countFor = (
  notes: readonly ItemNote[],
  group: Pick<ModuleGroup, "name">,
) => notes.filter((note) => note.item.name === group.name).length;
