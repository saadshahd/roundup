import type { Size } from "./emulator";

const NONE: Size = { cols: 0, rows: 0 };

/** The blank columns and rows an engine's own TUI leaves at the left and top of its view (OpenCode's session view); the Terminal crops them so the content fills the pane. */
const INDENT = new Map([["opencode", { cols: 2, rows: 1 }]]);

export const indentOf = (engine: string | null | undefined): Size => (engine ? INDENT.get(engine) : undefined) ?? NONE;
