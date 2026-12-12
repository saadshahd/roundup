import { hierarchy, treemap, treemapSquarify } from "d3-hierarchy";
import type { ProjectMap } from "@contracts/project/ProjectMap";
import { copy } from "./copy";
import { FILE_KINDS, type FileKind, kindOf } from "./fileKind";

/** One tile's subject: a folder or a file of a level, or the "+N smaller" tile holding the rest. */
export type Item = {
  kind: "folder" | "file" | "smaller" | "filekind";
  /** What a crumb reads; for a folded folder the inner folder's name. */
  name: string;
  /** What the tile reads; for a folded folder `apps/desktop`. */
  label: string;
  path: string;
  lines: number;
  files: number;
  description: string | null;
  children: Item[];
};

/** What sizes the tiles: a count of lines or of files. */
export type Metric = "lines" | "files";

export type Tile = { item: Item; x: number; y: number; width: number; height: number };

const MIN_WIDTH = 96;

const MIN_HEIGHT = 46;

const MAX_TILES = 90;

const folderOf = (path: string, description: string | null): Item => ({ kind: "folder", name: path.split("/").pop() ?? "", label: path.split("/").pop() ?? "", path, lines: 0, files: 0, description, children: [] });

/** The Project's folder tree over `files`, as `project.map` lists them unless a lens keeps only some. */
export const treeOf = ({ directories }: ProjectMap, files: ProjectMap["files"]): Item => {
  const descriptions = new Map(directories.map(directory => [directory.path, directory.description]));
  const root = folderOf("", descriptions.get("") ?? null);
  const folders = new Map<string, Item>([["", root]]);

  const folder = (path: string): Item => {
    const known = folders.get(path);

    if (known) return known;
    const made = folderOf(path, descriptions.get(path) ?? null);
    const slash = path.lastIndexOf("/");

    folder(slash < 0 ? "" : path.slice(0, slash)).children.push(made);
    folders.set(path, made);

    return made;
  };

  for (const file of files) {
    const slash = file.path.lastIndexOf("/");
    const name = file.path.slice(slash + 1);
    const parent = folder(slash < 0 ? "" : file.path.slice(0, slash));

    parent.children.push({ kind: "file", name, label: name, path: file.path, lines: file.lines, files: 1, description: null, children: [] });
  }

  const total = (item: Item) => {
    if (item.kind === "folder") for (const child of item.children) { total(child); item.lines += child.lines; item.files += child.files; }
  };

  total(root);

  return root;
};

const foldings = new WeakMap<Item, Item>();

/** A folder holding one folder and nothing else folds into it; the same item always folds into the same object, so a tile keeps its element when a level is sized again. */
const folded = (item: Item): Item => {
  const known = foldings.get(item);

  if (known) return known;
  const made = fold(item);

  foldings.set(item, made);

  return made;
};

const fold = (item: Item): Item => {
  let at = item;
  let label = item.label;

  while (at.kind === "folder" && at.children.length === 1 && at.children[0]?.kind === "folder") {
    at = at.children[0];
    label = `${label}/${at.label}`;
  }

  return at === item ? item : { ...at, label };
};

/** The items of a level holding `children`, largest first by `metric`. */
export const itemsOf = (children: readonly Item[], metric: Metric): Item[] => children.map(folded).sort((a, b) => b[metric] - a[metric] || a.label.localeCompare(b.label));

/** One tile per file kind that holds a file; each opens to the folder tree pruned to that kind's files. */
export const kindsOf = (map: ProjectMap): Item[] => {
  const groups = new Map<FileKind, ProjectMap["files"]>();

  for (const file of map.files) {
    const kind = kindOf(file.path);

    const group = groups.get(kind);

    if (group) group.push(file);
    else groups.set(kind, [file]);
  }

  return FILE_KINDS.flatMap(kind => {
    const files = groups.get(kind);

    if (!files) return [];
    const { children, lines, files: count } = treeOf(map, files);
    const label = copy.kinds[kind];

    return [{ kind: "filekind" as const, name: label, label, path: "", lines, files: count, description: null, children }];
  });
};

type Datum = { item: Item | null; value: number; children: Datum[] | undefined };

const place = (items: readonly Item[], width: number, height: number, metric: Metric): Tile[] => {
  const root = treemap<Datum>().tile(treemapSquarify).size([width, height])(
    hierarchy<Datum>({ item: null, value: 0, children: items.map(item => ({ item, value: Math.max(item[metric], 1), children: undefined })) }).sum(datum => datum.value),
  );

  return root.leaves().flatMap(leaf => leaf.data.item ? [{ item: leaf.data.item, x: leaf.x0, y: leaf.y0, width: leaf.x1 - leaf.x0, height: leaf.y1 - leaf.y0 }] : []);
};

const smallerOf = (items: readonly Item[]): Item => ({
  kind: "smaller", name: copy.smaller(items.length), label: copy.smaller(items.length), path: "",
  lines: items.reduce((sum, item) => sum + item.lines, 0), files: items.reduce((sum, item) => sum + item.files, 0), description: null, children: [...items],
});

/** Lays a level out; tiles too small to read, and those past the 90th, gather in one "+N smaller" tile and the level is laid out once more. */
export const layoutOf = (items: readonly Item[], width: number, height: number, metric: Metric): Tile[] => {
  if (items.length === 0 || width <= 0 || height <= 0) return [];

  const first = place(items, width, height, metric);
  let kept = first.filter((tile, at) => at < MAX_TILES && tile.width >= MIN_WIDTH && tile.height >= MIN_HEIGHT).map(tile => tile.item);

  // A level whose every tile is small stays whole, so opening "+N smaller" never shows itself again.
  if (kept.length === 0) kept = items.slice(0, MAX_TILES);

  if (kept.length === items.length) return first;

  return place([...kept, smallerOf(items.filter(item => !kept.includes(item)))], width, height, metric);
};

/** PM4a: the folder tiles of a level with no description. A folded tile counts once, by its last folder; "+N smaller" and file tiles count none. */
export const bareDirsOf = (tiles: readonly Tile[]): string[] => tiles.flatMap(({ item }) => item.kind === "folder" && item.description === null ? [item.path] : []);
