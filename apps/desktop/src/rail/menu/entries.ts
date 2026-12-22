import type { MenuEntry } from "../../ui/contextMenu";

export type Candidate = MenuEntry & { when?: boolean };

export const offered = (candidates: readonly Candidate[]): MenuEntry[] =>
  candidates.flatMap(({ when, ...entry }) => (when === false ? [] : [entry]));
