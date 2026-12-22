import { createSignal } from "solid-js";
import type { ProjectsState } from "./projects";

export const createProjectRenames = (projects: ProjectsState) => {
  const [renaming, setRenaming] = createSignal<ReadonlyMap<string, { name: string; revision: number }>>(new Map());
  let revisionCounter = 0;

  const rename = async (path: string, name: string, base?: string) => {
    const before = renaming().get(path)?.name ?? projects.tabs().find((tab) => tab.project.path === path)?.project.name;

    const revision = ++revisionCounter;
    setRenaming((all) => new Map(all).set(path, { name: before ?? name, revision }));
    const outcome = await projects.rename(path, name, base);

    if (renaming().get(path)?.revision !== revision) return outcome;
    setRenaming((all) => new Map([...all].filter(([key]) => key !== path)));

    return outcome;
  };

  return { renaming, rename };
};
