import { copy } from "./copy";

export type ShortName = { folder: string; name: string };

const split = (path: string): ShortName => ({ folder: path.slice(0, path.lastIndexOf("/") + 1), name: path.slice(path.lastIndexOf("/") + 1) });

const suffix = (parts: readonly string[], length: number) => parts.slice(-length).join("/");

export const shortNames = (paths: readonly string[]): ReadonlyMap<string, ShortName> => {
  const left = new Map(paths.map(path => [path, path.split("/")] as const));
  const named = new Map<string, ShortName>();

  for (let length = 1; left.size > 0; length++) {
    const owners = new Map<string, number>();

    for (const parts of left.values()) owners.set(suffix(parts, length), (owners.get(suffix(parts, length)) ?? 0) + 1);

    for (const [path, parts] of left) if (parts.length <= length || owners.get(suffix(parts, length)) === 1) {
      const short = split(suffix(parts, length));

      named.set(path, length > 1 && parts.length <= length && short.folder === "" ? { folder: copy.rootFolder, name: short.name } : short);
      left.delete(path);
    }
  }

  return named;
};

export const fullName = split;

export const lastDirectory = (path: string): ShortName => split(suffix(path.split("/"), 2));
