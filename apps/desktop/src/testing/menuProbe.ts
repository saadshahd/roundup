import { flush } from "solid-js";
import * as v from "valibot";
import { appSettingsPageSchema } from "../app/seam";
import type { AppSeam, MenuItem, NativeQuestion, RemovalQuestion, RemovalAnswer } from "../app/seam";

/** The last system menu a test seam showed, and how to answer it; every test seam writes it. */
type Probe = { shown: MenuItem[] | null; answer: ((id: string | null) => void) | null; count: number };

export const menuProbe: Probe = { shown: null, answer: null, count: 0 };

/** A test seam's `showContextMenu`: records the menu and waits for `answer`. */
export const probeMenu = (items: MenuItem[]): Promise<string | null> => new Promise((resolve) => {
  menuProbe.shown = items;
  menuProbe.count += 1;
  menuProbe.answer = resolve;
});

type ProjectMenuProbe = { path: string | null; items: MenuItem[] };

export const projectMenu: ProjectMenuProbe = { path: null, items: [] };

/** Deliver the native host's captured Project command through the fake App seam. */
export const openProjectPage = (command: string, path: string | null = document.querySelector(".project-tab") ? projectMenu.path : "/p") => {
  if (path === null) return;

  window.dispatchEvent(new CustomEvent("open-project-page", { detail: { path, command } }));
  // The host's command lands outside any event the App handles, so its writes settle here, as they would between two host messages.
  flush();
};

/** Native questions have no web DOM. The isolated harness observes and answers this boundary. */
type QuestionProbe = { shown: NativeQuestion | RemovalQuestion | null; answer: ((accepted: boolean | RemovalAnswer) => void) | null; count: number };

export const questionProbe: QuestionProbe = { shown: null, answer: null, count: 0 };

export const probeQuestion = (question: NativeQuestion): Promise<boolean> => new Promise(resolve => {
  questionProbe.shown = question;
  questionProbe.count++;
  questionProbe.answer = accepted => { questionProbe.shown = null; questionProbe.answer = null; resolve(accepted === true); };
});

/** The harness delivers a native button choice without drawing a web dialog. */
export const probeRemovalQuestion = (question: RemovalQuestion): Promise<RemovalAnswer> => new Promise(resolve => {
  questionProbe.shown = question;
  questionProbe.count++;
  questionProbe.answer = answer => {
    questionProbe.shown = null;
    questionProbe.answer = null;
    resolve(answer === true ? "this" : answer === false ? "cancel" : answer);
  };
});

/** The host's menu commands, as every test seam delivers them: window events. */
export const hostCommandSeam: Pick<AppSeam, "selectProjectMenu" | "onProjectPage" | "forkBranch" | "forkColour" | "forkMake" | "forkList" | "forkRename" | "forkRecolour" | "onForkSheet" | "onFeedback" | "onDockReopen" | "onAppSettings"> = {
  selectProjectMenu: async (path, items) => { projectMenu.path = path; projectMenu.items = items ?? []; },
  onProjectPage: (listener) => {
    const receive = (event: Event) => { if (event instanceof CustomEvent) listener(event.detail); };

    window.addEventListener("open-project-page", receive);

    return () => window.removeEventListener("open-project-page", receive);
  },
  forkBranch: async () => "fork",
  forkColour: async () => null,
  forkMake: async () => {},
  forkList: async () => [],
  forkRename: async () => {},
  forkRecolour: async () => {},
  onForkSheet: (listener) => {
    window.addEventListener("open-fork-sheet", listener);

    return () => window.removeEventListener("open-fork-sheet", listener);
  },
  onFeedback: (listener) => {
    window.addEventListener("open-feedback", listener);

    return () => window.removeEventListener("open-feedback", listener);
  },
  onDockReopen: (listener) => {
    window.addEventListener("dock-reopen", listener);

    return () => window.removeEventListener("dock-reopen", listener);
  },
  onAppSettings: (listener) => {
    const receive = (event: Event) => listener(v.parse(appSettingsPageSchema, event instanceof CustomEvent ? event.detail : undefined) ?? null);

    window.addEventListener("open-app-settings", receive);

    return () => window.removeEventListener("open-app-settings", receive);
  },
};
