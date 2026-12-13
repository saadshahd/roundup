import { plainFailure } from "../app/refusalCopy";
import { createEventListener } from "@solid-primitives/event-listener";
import * as v from "valibot";
import { createEffect, createMemo, createSignal, onCleanup, onSettled, Show, untrack } from "solid-js";
import type { ConnectedProject } from "../state/connectedProject";
import { createDraftField } from "../state/draftField";
import type { Applied } from "../app/pending";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import type { Screens } from "../terminal/screens";
import { createCopyFeedback } from "../ui/CopyButton";
import { Editable } from "../ui/Editable";
import { FlatTab } from "../ui/FlatTab";
import { IconButton } from "../ui/IconButton";
import { contextMenu, linkEntries, openOnRelease } from "../ui/contextMenu";
import { Icon } from "../ink/Icon";
import { createCut } from "../ink/Tip";
import { Tip } from "../ui/Tip";
import { markRenamed, RenameMark, RenameShell } from "../ui/RenameShell";
import { ProgramStatusMark, tabLabel } from "../terminal/programStatus";
import { age } from "../shelf/Age";
import { useDisplayNow } from "../state/clock";
import { provideFocusTarget } from "../keys/focus";
import { copy } from "./copy";

/** Calls `leave` each time the App window loses focus, until the returned function runs. */
const onWindowBlur = (leave: () => void) => {
  // listener-owner: the caller runs the returned function to remove it.
  window.addEventListener("blur", leave);

  return () => window.removeEventListener("blur", leave);
};

type Field = ReturnType<typeof createDraftField<any>>;

type ListedDraft = ReturnType<ConnectedProject["drafts"]["list"]>[number];

const appliedOrRefused = (failure: string | null): Applied<null> =>
  failure === null ? { kind: "applied", value: null } : { kind: "refused", error: new Error(failure), thrown: failure };

/** On an input's first focus, once the library has left its caret at the end: restores `caret`, else selects the whole text. */
const createFirstFocusSelection = (caret: () => ListedDraft["selection"]) => {
  let done = false;

  return (input: HTMLInputElement) => {
    if (done) return;
    done = true;
    queueMicrotask(() => {
      if (document.activeElement !== input) return;
      const restored = caret();

      if (restored) input.setSelectionRange(restored.start, restored.end, restored.direction);
      else input.select();
    });
  };
};

/** Everything a Terminal tab reads from the Bubbles that owns it. */
export type TabContext = {
  props: { screens: Screens };
  connected: ConnectedProject;
  schema: v.GenericSchema<any, any>;
  drafts: ConnectedProject["drafts"];
  records: () => ReturnType<ConnectedProject["drafts"]["list"]>;
  editing: () => { id: string } | null;
  setEditing: (value: { id: string } | null | ((prior: { id: string } | null) => { id: string } | null)) => void;
  shown: () => readonly TerminalInfo[];
  nameFor: (terminal: TerminalInfo) => string;
  placeOf: (id: string) => { min: boolean };
  toggleMinimised: (id: string, wasMin?: boolean) => void;
  readOnly: () => boolean;
  rename: (terminal: TerminalInfo, value: string) => string | null;
  setFailure: (value: { message: string; terminal: { id: string; incarnation: string } | null } | null) => void;
  clearItemFailure: (terminal: { id: string; incarnation: string }) => void;
  lastTarget: () => string | null;
  close: (id: string) => void | Promise<void>;
  bubbleMenus: Map<string, (event: MouseEvent) => void>;
};

export const Tab = (tabProps: { id: string; ctx: TabContext }) => {
  // The context is built once by Bubbles and never replaced.
  // oxlint-disable-next-line solid/reactivity
  const { props, connected, schema, drafts, records, editing, setEditing, shown, nameFor, placeOf, toggleMinimised, readOnly, rename, setFailure, clearItemFailure, lastTarget, close, bubbleMenus } = tabProps.ctx;
  const { rail, app } = connected;
  const id = tabProps.id;
  const terminal = () => shown().find((candidate) => candidate.id === id)!;

  const name = () => nameFor(terminal());
  const [nameRef, nameCut] = createCut();
  let closeButton: HTMLButtonElement | undefined;
  provideFocusTarget(`bubble.${id}.close`, () => closeButton);
  let destination = Object.freeze({ surface: "bubbles", object: untrack(() => terminal().incarnation), recipient: id });
  createEffect(createMemo(() => editing()?.id === id), editingHere => editingHere ? drafts.editor(destination) : undefined);
  const current = () => records().filter(draft => draft.destination.object === terminal().incarnation && draft.destination.recipient === id && draft.status === "draft").at(-1);
  let base = "";
  let initial = "";
  let from: { revision: string } | undefined;
  let selection: ListedDraft["selection"] = null;
  let restored: "none" | "current" = "none";
  const [changed, change] = createSignal(false);
  const [typed, setTyped] = createSignal("");
  // One draft field per rename: a new session opens a new one over the retained revision it started from.
  /** Whether this rename holds a draft: it opened on a retained one, or the owner has typed. */
  const kept = () => restored !== "none" || changed();

  const submitMode = () => restored === "current" && !changed() ? "enter" : "both";

  const retainedFor = (target: { object: string }) => current() ?? records().filter(draft => draft.destination.object === target.object && draft.destination.recipient === id && draft.status === "failed").at(-1);

  const names = (saved?: { name: string; base: string }) => ({ initial: saved?.name ?? name(), base: saved?.base ?? name() });
  const origin = (retained?: ListedDraft) => ({ from: retained ? { revision: retained.revision } : undefined, selection: retained?.selection ?? null });

  const start = () => {
    const target = Object.freeze({ surface: "bubbles", object: terminal().incarnation, recipient: id });
    const retained = retainedFor(target);
    const parsed = retained && v.safeParse(schema, retained.value);
    const saved = parsed?.success ? parsed.output : undefined;

    if (!terminal().running || readOnly() || (retained && !saved)) return;

    destination = target;
    restored = retained ? "current" : "none";
    ({ initial, base } = names(saved));
    ({ from, selection } = origin(retained));
    change(false);
    setTyped(initial);
    setEditing({ id });
  };

  const capture = (draft: Field, input: HTMLInputElement) => {
    const caret = { start: input.selectionStart ?? 0, end: input.selectionEnd ?? 0, direction: input.selectionDirection ?? "none" };

    // The draft keeps its own revision while it reads the same name; only the caret moves.
    if (draft.draft()?.value.name === input.value) {
      draft.select(caret);

      return;
    }

    draft.keep({ name: input.value, base }, caret);
  };

  createEffect(createMemo(() => terminal().incarnation !== destination.object || !terminal().running || readOnly()), stale => {
    if (stale) setEditing(prior => prior?.id === id ? null : prior);
  });

  /** Saves the name; the kept draft is sent with it. */
  const commit = async (draft: Field, value: string) => {
    const live = rail.terminals().find(candidate => candidate.incarnation === destination.object && candidate.id === id && candidate.running);

    // A moved original keeps the draft in the field it was typed in.
    if (!live || readOnly() || base !== nameFor(live)) return;

    const renamed = async () => appliedOrRefused(rename(live, value));

    // Enter, a click elsewhere: the owner's own send, so a recovered name goes too. An untouched name has no draft to send.
    if (kept()) draft.save();
    const sent = await (kept() ? draft.send(renamed) : renamed());

    if (sent.kind === "applied") {
      clearItemFailure(live);

      if (value.trim() !== "" && value !== base) markRenamed(`terminal:${id}`);

      return;
    }

    if (sent.kind === "refused") setFailure({ message: plainFailure(sent.error), terminal: live });
  };

  // The check shows exactly when Enter would send a new name (U8132a).
  const sendable = () => typed().trim() !== "" && typed().trim() !== name() && base === name();

  const now = useDisplayNow(() => terminal().status !== undefined);

  /** PS12.3: the program's label (the Kind's word when empty) and its age, as the Rail row shows them (PS10.2). */
  const tip = () => {
    const status = terminal().status;

    return status ? `${tabLabel(name(), status)} · ${age(status.since, now())}` : name();
  };

  const tab = () => document.querySelector<HTMLElement>(`button.terminal-tab[data-bubble="${id}"]`);

  /** U2694b: the tab and Bubble share actions and the same rename editor. */
  const copied = createCopyFeedback();
  createEffect(createMemo(() => terminal().incarnation), copied.reset);

  const tabMenu = (x: number, y: number) => {
    const agents = rail.nodes;
    const target = terminal();

    return contextMenu(app, [
      { id: "rename", label: copy.rename, run: start },
      ...linkEntries(app, { kind: "terminal", id: id }, agents, (node) => rail.exitOf(node) === null, message => setFailure({ message, terminal: target }), () => clearItemFailure(target), copied),
      { id: "close", label: copy.close, shortcut: lastTarget() === id ? copy.closeChord : undefined, run: () => close(id) },
    ], x, y);
  };

  const menu = (event: MouseEvent) => openOnRelease(event, (x, y) => void tabMenu(x, y));
  bubbleMenus.set(id, menu);
  onCleanup(() => bubbleMenus.delete(id));

  return <>
    <FlatTab class="terminal-tab-pair" onContextMenu={menu} selected={!placeOf(id).min} data-bubble={id}>
      <Show when={editing()?.id === id ? editing() : null} keyed fallback={
        <Tip kind="changing" class="ink-tip terminal-tab-tip" content={<span class="terminal-tab-tip-label">{tip()}</span>} cut={() => nameCut() || !!terminal().status}>
          {(trigger) => (
            <button {...trigger({ onClick: () => toggleMinimised(id) })} type="button" data-button="quiet" data-reads={!placeOf(id).min ? "text" : undefined} class="terminal-tab" data-bubble={id}
              aria-label={tabLabel(name(), terminal().status)} aria-describedby={!terminal().status && props.screens.unseen(id) ? `terminal-state-${id}` : undefined} aria-pressed={placeOf(id).min ? "false" : "true"}
              onDblClick={() => start()}>
              <span class="terminal-tab-name" ref={nameRef}>{copied.copied() ? copy.copied : name()}</span>
              <span class="terminal-tab-slot"><Show when={terminal().status} fallback={<Show when={props.screens.unseen(id)}><span id={`terminal-state-${id}`} class="terminal-tab-unseen" data-state="" role="img" aria-label={copy.unseenOutput} /></Show>}>{status => <ProgramStatusMark status={status()} />}</Show></span>
            </button>
          )}
        </Tip>
      }>{_edit => {
        const draft = createDraftField(drafts, destination, schema, from);

        return <div class="terminal-tab terminal-tab-editor" data-bubble={id} data-pressed={String(!placeOf(id).min)}>
          <Editable.Root selectOnFocus={false} defaultValue={initial} activationMode="none" submitMode={submitMode()} finalFocusEl={tab}
            onValueCommit={({ value }) => commit(draft, value)}
            onEditChange={({ edit }) => { if (!edit) setEditing(null); }}>
            <Editable.Context>{(api) => {
              let cancelling = false;
              let field: HTMLInputElement | undefined;
              const [typing, setTyping] = createSignal<HTMLInputElement>();

              createEventListener(typing, "keydown", event => {
                const input = typing();

                if (!input || event.key !== "Escape" || event.isComposing) return;

                if (kept() || input.value !== initial) capture(draft, input);
                // Ark blurs before onEditChange; cancellation must close through that callback.
                cancelling = true;
                event.preventDefault();
                event.stopPropagation();
                api().cancel();
              });

              onSettled(() => {
                api().edit();
                // Switching away from the App saves a changed name; an untouched one stays open.
                const leaveApp = () => { if (submitMode() === "both" && field && field.value !== initial) api().submit(); };

                // onSettled refuses onCleanup, so the cleanup it returns removes the listener.
                return onWindowBlur(leaveApp);
              });

              const select = createFirstFocusSelection(() => selection);

              // The library ends an edit whose text did not change without committing it; Enter still settles a restored draft and reports a moved original.
              const enterOnUnchanged = (event: KeyboardEvent & { currentTarget: HTMLInputElement }) => {
                if (event.key === "Enter" && !event.isComposing && event.currentTarget.value === initial) void commit(draft, initial);
              };

              return <><Editable.Area><Editable.Preview /><Editable.Input class="field-inline rename-field" placeholder={name()} spellcheck="false" autocorrect="off" autocapitalize="off" aria-label={copy.terminalName}
              onFocusIn={event => select(event.currentTarget)}
              onBlur={() => { if (!cancelling && submitMode() === "enter") setEditing(null); }}
              onKeyDown={enterOnUnchanged}
              onInput={event => { change(true); setTyped(event.currentTarget.value); capture(draft, event.currentTarget); }}
              onSelect={event => { if (document.activeElement === event.currentTarget && kept()) capture(draft, event.currentTarget); }} ref={(input: HTMLInputElement) => {
              field = input;
              setTyping(input);
            }} /></Editable.Area><RenameShell changed={sendable()} save={() => api().submit()} /></>;
            }}</Editable.Context>
          </Editable.Root>
          <span class="terminal-tab-slot"><Show when={props.screens.unseen(id)}><span id={`terminal-state-${id}`} class="terminal-tab-unseen" data-state="" role="img" aria-label={copy.unseenOutput} /></Show></span>
        </div>;
      }}
      </Show>
      <RenameMark object={`terminal:${id}`} />
      <IconButton icon="close" ref={closeButton} aria-label={copy.closeTerminal(name())} onClick={() => void close(id)}><Icon name="x" /></IconButton>
    </FlatTab>
  </>;
};
