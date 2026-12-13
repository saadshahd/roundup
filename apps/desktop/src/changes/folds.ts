import { createSignal, untrack } from "solid-js";
import * as v from "valibot";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import { storageOpened, storageSchema, storedValue } from "../state/storage";

const schema = storageSchema("roundup:changes-folds", v.record(v.string(), v.record(v.string(), v.nullable(v.string()))));

type Folds = v.InferOutput<typeof schema>;

const storage = storedValue("roundup:changes-folds", schema);

const [written, setWritten] = createSignal<Folds | null>(() => {
  storageOpened();

  return null;
});

let pending = 0;

const all = (): Folds => {
  storageOpened();

  return written() ?? storage.read() ?? {};
};

const save = (next: Folds): void => {
  setWritten(next);
  pending += 1;
  void storage.write(next).then(failure => {
    pending -= 1;

    if (pending === 0 && failure === null) setWritten(null);
  });
};

export const createFolds = (agent: string, listed: () => readonly ChangedFile[]) => {
  const mine = () => all()[agent] ?? {};

  const folded = (path: string) => Object.hasOwn(mine(), path);

  const changed = (file: ChangedFile) => folded(file.path) && mine()[file.path] !== file.blob;

  const toggle = (file: ChangedFile) => {
    const current = untrack(all);
    const open = untrack(listed);
    const paths = new Set(open.map(each => each.path));
    const kept = Object.fromEntries(Object.entries(current[agent] ?? {}).filter(([path]) => open.length === 0 || paths.has(path)));

    if (Object.hasOwn(kept, file.path)) delete kept[file.path]; else kept[file.path] = file.blob;

    const others = Object.fromEntries(Object.entries(current).filter(([key]) => key !== agent));

    save(Object.keys(kept).length === 0 ? others : { ...others, [agent]: kept });
  };

  return { folded, changed, toggle };
};

export type AgentFolds = ReturnType<typeof createFolds>;
