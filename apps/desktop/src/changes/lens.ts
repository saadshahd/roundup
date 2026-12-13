import type { ChangedFile } from "@contracts/agent/ChangedFile";
import { groupModules, isTest, noiseOf, type Grouped } from "./modules";

export type Lens = "modules" | "logic" | "tests";

export const LENSES: readonly Lens[] = ["modules", "logic", "tests"];

export const OVERVIEW = "o";

const inLens = (lens: Lens, path: string) => noiseOf(path) !== undefined || lens === "modules" || (lens === "tests") === isTest(path);

export const groupLens = (files: readonly ChangedFile[], lens: Lens): Grouped => groupModules(files.filter(file => inLens(lens, file.path)));

export const narrow = (grouped: Grouped, letters: string): Grouped => {
  const wanted = letters.toLowerCase();
  const matching = (files: readonly ChangedFile[]) => files.filter(file => file.path.toLowerCase().includes(wanted));

  return {
    modules: grouped.modules.map(module => ({ ...module, files: matching(module.files) })).filter(module => module.files.length > 0),
    noise: grouped.noise.map(noise => ({ ...noise, files: matching(noise.files) })).filter(noise => noise.files.length > 0),
  };
};

export const lensAfter = (lens: Lens, step: 1 | -1): Lens => LENSES[(LENSES.indexOf(lens) + step + LENSES.length) % LENSES.length] ?? lens;
