import { createNow, DisplayClockContext } from "../state/clock";
// fallow-ignore-file duplicate-export -- AGENT is this fixture’s actor; toastFixture owns a different actor with the same local name.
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
// PadDrawer loads the editor lazily; evaluating it here keeps its cold load (seconds on a loaded CI runner) out of the first test's 5 s.
import "./PadRichEditor";

// jsdom has no layout; ProseMirror asks a Range for its rectangles when a selection moves.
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

/** The Shelf and the Drawer over a fake Daemon whose Pads are `state.pads`, with `AGENT` off the Rail unless `onRail`; `state.history` answers `provenance.history`. */
export const openShelf = async (pads: Pad[], onRail = false, keepDrafts = false, project = "/p", reading: { now?: number; read?: Record<string, string> | null; search?: boolean; wrap?: (app: ReturnType<typeof createFakeApp>) => void } = {}) => {
  if (!keepDrafts) localStorage.removeItem(`roundup:drafts:${project}`);

  // An empty read record: the Pads are unread, so they list above the folds (U7499b); only the first list of a Project with no record counts them read.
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
      can_resume: false, has_conversation: false, feedback_draft: false, yolo: false,
      channel: null,
      stray: [],
      model: null,
      effort: null,
      engine: null,
      work: null,
      ...onRail ? { kind: "agent" as const, can_make_workstream: false, can_save_as_mode: false, can_continue_here: false } : { kind: "workstream" as const, auto: false },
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

  await waitFor(() => expect(document.querySelector(".pads-count-line")).not.toBeNull());

  // The Pads tab lists no other Pad until its search opens (PA6).
  if (reading.search !== false) {
    fireEvent.click(document.querySelector<HTMLElement>(".pads-count-line")!);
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

/** The Pad's surface is a ProseMirror document, so a test types by replacing it through the Milkdown editor the drawer created. */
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

/** The `.pad-name` button of the listed Pad `name`. A Pad that needs no one lists only under the count line's search (PA5); opening it lists it, and the list redraws its rows once more before it settles. */
export const findPadRow = async (name: string) => {
  const find = () => [...document.querySelectorAll<HTMLButtonElement>(".pad-name")].find(row => row.textContent === name);

  const listed = () => waitFor(() => {
    const line = document.querySelector<HTMLElement>('.pads-count-line[aria-expanded="false"]');

    if (!find() && line) fireEvent.click(line);

    expect(find()).toBeDefined();
  });

  await listed();
  await new Promise(resolve => setTimeout(resolve));
  await listed();

  return find()!;
};

type Direct = { connected: Awaited<ReturnType<typeof connectProject>>; pads: readonly Pad[]; sharing?: Sharing };

/** Resolves with what an opened Pad shows: its walk, or its editor. */
export const padShown = () => waitFor(() => document.querySelector<HTMLElement>("[data-walk]") ?? screen.queryByLabelText<HTMLElement>("Pad body", { selector: '[role="textbox"]' }) ?? Promise.reject(new Error("no Pad shown")), { timeout: 5000 });

/** PW11: opens a Pad's Drawer as the user finds it, the walk of a Pad with text, the editor of an empty or kept-draft Pad; resolves with what shows. */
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

/** Presses Edit on an opened Pad when it shows its walk; a Pad that opened in Edit needs no press. */
export const editShown = async () => { if ((await padShown()).matches("[data-walk]")) await pressEdit(); };

/** Opens a Pad's Drawer, presses Edit when a walk shows, and returns its scroll root with textarea-shaped `value` accessors over the document, so a test can type `fireEvent.input(field, { target: { value } })` and read what the Pad holds. */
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

/** Join the owning list's read; observing dispatch alone races its result and conflict effects. A push reads its one row with `pad.get` (RE8934a); only a fallback calls `pad.list` again. */
export const waitForReload = async (app: FakeApp, atLeast = 1) => {
  const reads = (method: string) => app.calls.filter(call => call.method === method).length;

  await waitFor(() => expect(reads("pad.list") > atLeast || reads("pad.get") > 0).toBe(true));
  const settled = reloaded.get(app);

  if (!settled) throw new Error("No mounted Pad list owns this read");
  await settled();
  // A changed Revision is then read with `pad.read`, which settles a macrotask after the list does.
  await new Promise(resolve => setTimeout(resolve, 0));
  flush();
};

/** A resolved `pad.write` reply reaches `write`'s `adopt` call (PadDrawer.tsx) one microtask after a test's own `await` on the reply: `rpc` (fakeApp.ts) is itself `async`, so unwrapping the handler's promise takes one more turn than the test's direct `await` on that same promise. A test awaits this, after resolving a deferred `pad.write` reply, before the next input that depends on `adopt` having run. */
export const writeAdopted = () => Promise.resolve();
