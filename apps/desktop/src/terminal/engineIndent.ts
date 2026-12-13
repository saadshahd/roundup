import type { Size } from "./emulator";

const NONE: Size = { cols: 0, rows: 0 };

const INDENT = new Map([["opencode", { cols: 2, rows: 1 }]]);

export const indentOf = (engine: string | null | undefined): Size =>
  (engine ? INDENT.get(engine) : undefined) ?? NONE;
