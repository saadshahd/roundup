export const withHomeAsTilde = (path: string) => path.replace(/^\/(?:Users|home)\/[^/]+(?=\/|$)/, "~");

export const folderName = (path: string) => path.split("/").filter(Boolean).at(-1) ?? path;

export const versionNumber = (text: string) => text.match(/\d+(?:\.\d+)+/)?.[0] ?? text;
