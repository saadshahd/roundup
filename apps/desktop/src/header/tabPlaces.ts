import type { App } from "../app/seam";
import { copy } from "../app/copy";
import { plainFailure } from "../app/refusalCopy";
import { projectKeyOf } from "../projectLink";
import { goToSetting } from "../settings/place";
import type { TabPlaces } from "./ProjectTab";

export const tabPlaces = (appOf: () => App, fail: (message: string) => void) => {
  const opened = (opening: Promise<void>) => void opening.catch((error: Error) => fail(plainFailure(error)));

  return (path: string): TabPlaces => {
    const app = appOf();

    return {
      link: async () => {
        try {
          await app.writeClipboardText(copy.projectLink(encodeURIComponent(await projectKeyOf(app.forProject(path)))));

          return true;
        } catch (error) {
          if (!(error instanceof Error)) throw error;
          fail(plainFailure(error));

          return false;
        }
      },
      folder: () => opened(app.openTarget({ kind: "path", path, line: null })),
      editor: () => opened(app.openInEditor(path)),
      settings: () => { goToSetting("project", null, path); },
    };
  };
};
