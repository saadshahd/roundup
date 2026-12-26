import { createNow, DisplayClockContext } from "../state/clock";
import { padReadStorage } from "./padRead";
import { usePadList } from "./padList";
import { fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { expect } from "vitest";
import { createSignal, flush, Show } from "solid-js";
import type { Actor } from "@contracts/Actor";
import type { Touch } from "@contracts/Touch";
import type { Pad } from "@contracts/pad/Pad";
import { RpcError } from "../app/seam";
import { DrawerHost } from "../drawer/DrawerHost";
import { createFakeApp } from "../testing/fakeApp";
import { ToastHost } from "../testing/toastHost";
import type { FakeApp } from "../testing/fakeApp";
import { TextSelection } from "@milkdown/kit/prose/state";
import { editorViewCtx } from "@milkdown/kit/core";
import { Editor } from "@milkdown/kit/core";
import { getMarkdown, replaceAll } from "@milkdown/kit/utils";
import { padHandlers } from "../testing/stores";
import { showEverything, withScopeRow } from "../testing/showEverything";
import type { PadStore } from "../testing/stores";
import {
  connectProject,
  ConnectedProjectContext,
} from "../state/connectedProject";
import { Pads } from "./Pads";
import { SharingContext, type Sharing } from "../share/sharing";
import { PadCentre } from "./PadCentre";
import "./PadRichEditor";

Range.prototype.getClientRects ??= () => document.body.getClientRects();

Range.prototype.getBoundingClientRect ??= () => new DOMRect();

const [directSharing, setDirectSharing] = createSignal<Sharing | null>(null);

export const AGENT: Actor = { kind: "agent", id: "agent-7f3", parent: null };

const AGENT_NAME = "auth-refactor";

export const padOf = (name: string, _actor: Actor, text = ""): Pad => ({
  incarnation: `fixture-${name}`,
  name,

  text,
  updated_at: 0,
  revision: 1,
  creator: { kind: "user" as const, id: "you", parent: null },
  home: null,
  visibility: "shown" as const,
});

export const CONFLICT = -32003;

export { RpcError };

export type Deferred<T> = {
  promise: Promise<T>;
  resolve(value: T): void;
  reject(error: Error): void;
};

export const deferred = <T,>(): Deferred<T> => {
  let resolve: (value: T) => void = () => {};

  let reject: (error: Error) => void = () => {};

  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });

  return { promise, resolve, reject };
};

const reloaded = new WeakMap<FakeApp, () => Promise<void>>();

export const openShelf = async (pads: Pad[], onRail = false, keepDrafts = false, project = "/p", reading: { now?: number; read?: Record<string, string> | null; search?: boolean; bare?: boolean; wrap?: (app: ReturnType<typeof createFakeApp>) => void } = {}) => {
  if (!keepDrafts) localStorage.removeItem(`roundup:drafts:${project}`);

  if (reading.read !== null) padReadStorage(project).write(reading.read ?? {});
  const history: Touch[] = [];
  const state: PadStore = { pads, history };
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => withScopeRow([
    {
      id: AGENT.id,
      name: AGENT_NAME,
      parent: null,
      order: 0,
      status: null,
      attempt: "1", status_revision: null,
      terminal_id: onRail ? `t-${AGENT.id}` : null,
      worktree: null,
      can_resume: false, has_conversation: false, feedback_drafts: 0, yolo: false,
      channel: null,
      stray: [],
      waits: [],
      model: null,
      effort: null,
      engine: null,
      work: null,
      ...onRail ? { kind: "agent" as const, can_make_workstream: false, can_save_as_mode: false, can_continue_here: false, can_call_it_a_day: false, can_pick_up: false, can_switch_permissions: false } : { kind: "workstream" as const, auto: false },
    },
  ]);
  Object.assign(app.handlers, padHandlers(state, () => {}));
  reading.wrap?.(app);

  const connected = await connectProject(
    app,
    { name: "p", path: project },
    () => false,
    () => reading.now ?? 0,
  );

  await showEverything(connected);

  const Content = () => {
    const list = usePadList();
    reloaded.set(app, list.settled);

    return <>
      <div class="shelf"><Pads /></div>
      <DrawerHost drawer={connected.drawer} reducedMotion={() => true} />
      <Show when={directSharing()} fallback={<PadCentre />}>{sharing => <SharingContext value={sharing()}><PadCentre /></SharingContext>}</Show>
    </>;
  };

  render(() => {
    const now = createNow(() => 0, () => false);

    return <DisplayClockContext value={now.subscribe}><ToastHost><ConnectedProjectContext value={connected}><Content /></ConnectedProjectContext></ToastHost></DisplayClockContext>;
  });

  if (reading.bare === true) return { app, state, connected, calls: () => app.calls.map((call) => call.method) };

  await waitFor(() => expect(document.querySelector(".pads-search, [data-pad-need], .empty-state")).not.toBeNull());

  if (reading.search !== false) {
    await waitFor(() => expect(document.querySelectorAll("[data-shelf-row]")).toHaveLength(pads.filter(pad => !pad.need).length));
  } else {
    await waitFor(() => expect(app.calls.some(call => call.method === "pad.list")).toBe(true));
    await reloaded.get(app)?.();
  }

  return {
    app,
    state,
    connected,
    calls: () => app.calls.map((call) => call.method),
  };
};

const editors: Editor[] = [];

let tracking = false;

const trackEditors = () => {
  if (tracking) return;

  tracking = true;
  const make = Editor.make.bind(Editor);

  Editor.make = () => {
    const editor = make();

    editors.push(editor);

    return editor;
  };
};

export const findPadRow = async (name: string) => {
  const find = () => [...document.querySelectorAll<HTMLButtonElement>(".pad-name")].find(row => row.textContent === name);

  const listed = () => waitFor(() => expect(find()).toBeDefined());

  await listed();
  await new Promise(resolve => setTimeout(resolve));
  await listed();

  return find()!;
};

type Direct = { connected: Awaited<ReturnType<typeof connectProject>>; pads: readonly Pad[]; sharing?: Sharing };

export const padShown = () => waitFor(() => document.querySelector<HTMLElement>("[data-walk]") ?? screen.queryByLabelText<HTMLElement>("Pad body", { selector: '[role="textbox"]' }) ?? Promise.reject(new Error("no Pad shown")), { timeout: 5000 });

export const openWalk = async (name: string, direct?: Direct) => {
  trackEditors();

  if (direct) {
    setDirectSharing(direct.sharing ?? null);
    direct.connected.padCentre.open(name);
  } else {
    const row = await findPadRow(name);

    for (const group of row.closest(".pads-tab")!.querySelectorAll<HTMLElement>("[data-shelf-group]")) {
      const control = group.querySelector<HTMLElement>(".shelf-group-control");

      if (group.contains(row) && control?.getAttribute("aria-expanded") === "false") fireEvent.click(control);
    }

    const button = await within(row.parentElement!).findByRole("button", { name });
    button.focus({ preventScroll: true });
    fireEvent.keyDown(button, { key: "Enter", code: "Enter" });
  }

  return padShown();
};

export const pressEdit = async () => fireEvent.click(await screen.findByRole("button", { name: "Edit" }));

export const editShown = async () => { if ((await padShown()).matches("[data-walk]")) await pressEdit(); };

export const openPad = async (name: string, direct?: Direct) => {
  await openWalk(name, direct);
  await editShown();

  const surface = await screen.findByLabelText<HTMLElement>("Pad body", { selector: '[role="textbox"]' }, { timeout: 5000 });
  const root = surface.closest<HTMLElement>(".pad-editor");
  const editor = editors.at(-1);

  if (!root || !editor) throw new Error("Pad surface did not open");

  Object.defineProperties(root, {
    value: {
      configurable: true,
      get: () => editor.action(getMarkdown()).replace(/\n$/, ""),
      set: (text: string) => editor.action(replaceAll(text)),
    },
    readOnly: { configurable: true, get: () => surface.getAttribute("contenteditable") !== "true" },
    selectionStart: { configurable: true, get: () => editor.action(ctx => ctx.get(editorViewCtx).state.selection.from) },
    selectionEnd: { configurable: true, get: () => editor.action(ctx => ctx.get(editorViewCtx).state.selection.to) },
    selectionDirection: { configurable: true, get: () => editor.action(ctx => {
      const { anchor, head } = ctx.get(editorViewCtx).state.selection;

      return anchor === head ? "none" : anchor < head ? "forward" : "backward";
    }) },
    setSelectionRange: { configurable: true, value: (start: number, end: number, direction: string) => editor.action(ctx => {
      const view = ctx.get(editorViewCtx);
      view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, direction === "backward" ? end : start, direction === "backward" ? start : end)));
    }) },
  });

  // SAFETY: the root has the value and readOnly accessors installed above; input writes still dispatch real ProseMirror transactions.
  return root as HTMLTextAreaElement;
};

export const waitForReload = async (app: FakeApp, atLeast = 1) => {
  const reads = (method: string) => app.calls.filter(call => call.method === method).length;

  await waitFor(() => expect(reads("pad.list") > atLeast || reads("pad.get") > 0).toBe(true));
  const settled = reloaded.get(app);

  if (!settled) throw new Error("No mounted Pad list owns this read");
  await settled();
  await new Promise(resolve => setTimeout(resolve, 0));
  flush();
};

export const writeAdopted = () => Promise.resolve();

export const renamePadRow = async (name: string) => {
  const button = (await screen.findByText(name, { selector: ".shelf-title" })).closest<HTMLElement>(".pad-name")!;
  button.focus();
  fireEvent.keyDown(button, { key: "F2" });
};
