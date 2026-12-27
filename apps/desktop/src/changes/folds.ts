import { untrack } from "solid-js";
import * as v from "valibot";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import { startsFolded } from "./modules";
import { keptValue, storageSchema } from "../state/storage";

const schema = storageSchema("roundup:changes-folds", v.record(v.string(), v.record(v.string(), v.nullable(v.string()))));

type Folds = v.InferOutput<typeof schema>;

const kept = keptValue("roundup:changes-folds", schema);

const all = (): Folds => kept.read() ?? {};

export const createFolds = (agent: string, listed: () => readonly ChangedFile[]) => {
  const mine = () => all()[agent] ?? {};

  const toggled = (path: string) => Object.hasOwn(mine(), path);

  const folded = (file: ChangedFile) => toggled(file.path) !== startsFolded(file);

  const changed = (file: ChangedFile) => toggled(file.path) && !startsFolded(file) && mine()[file.path] !== file.blob;

  const toggle = (file: ChangedFile) => {
    const current = untrack(all);
    const open = untrack(listed);
    const paths = new Set(open.map(each => each.path));
    const left = Object.fromEntries(Object.entries(current[agent] ?? {}).filter(([path]) => open.length === 0 || paths.has(path)));

    if (Object.hasOwn(left, file.path)) delete left[file.path]; else left[file.path] = file.blob;

    const others = Object.fromEntries(Object.entries(current).filter(([key]) => key !== agent));

    kept.write(Object.keys(left).length === 0 ? others : { ...others, [agent]: left });
  };

  const show = (path: string | undefined) => {
    const file = untrack(listed).find(each => each.path === path);

    if (file && startsFolded(file) && untrack(() => folded(file))) toggle(file);
  };

  return { folded, changed, toggle, show };
};

export type AgentFolds = ReturnType<typeof createFolds>;
