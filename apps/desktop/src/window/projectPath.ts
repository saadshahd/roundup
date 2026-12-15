/** The home folder of a macOS or Linux path becomes `~`; any other path stays whole. */
export const withHomeAsTilde = (path: string) => path.replace(/^\/(?:Users|home)\/[^/]+(?=\/|$)/, "~");

/** The last folder of a path: the name a Project goes by. */
export const folderName = (path: string) => path.split("/").filter(Boolean).at(-1) ?? path;

/** The dotted number of an engine's `--version` text: "opencode v2.5.1" and "2.1.348 (Claude Code)" read "2.5.1" and "2.1.348". */
export const versionNumber = (text: string) => text.match(/\d+(?:\.\d+)+/)?.[0] ?? text;
