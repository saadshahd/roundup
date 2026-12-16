export const withHomeAsTilde = (path: string) => path.replace(/^\/(?:Users|home)\/[^/]+(?=\/|$)/, "~");

export const folderName = (path: string) => path.split("/").filter(Boolean).at(-1) ?? path;

export const versionNumber = (text: string) => {
  const found = text.match(/\d+(?:\.\d+)+/);

  return found ? found[0] : text;
};
