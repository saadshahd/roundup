import { isDoor } from "../state/doorNode";
import type { KeyText } from "../keys/chords";
import { Dialog, DialogContent } from "@ui-sdk/solid/dialog";
import { captureFocus, focusTarget, queueFocus } from "../keys/focus";
import { writeText } from "../app/clipboard";
import { dismissable } from "../ink/recovery";
import { DialogFailure, StatusNote } from "../ink/MountedLine";
import { createEffect, createMemo, createSignal, flush, For, onCleanup, Show, untrack } from "solid-js";
import { createCopyFeedback } from "../ui/CopyButton";
import * as v from "valibot";
import type { RpcError } from "../app/seam";
import type { ActionRow } from "@contracts/action/ActionRow";
import { createReply } from "../state/read";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { KindGlyph } from "../ink/KindGlyph";
import { errorCause, Line, shownKind } from "../ink/FailureLine";
import { Combobox } from "../ui/Combobox";
import { trackSurface } from "../ui/openSurfaces";
import { useConnectedProject } from "../state/connectedProject";
import { captureActions, modalOutside, modalOpen, registerKeys } from "../keys/registry";
import { CHORDS, LEADER, SWITCHER_CLOSE, SWITCHER_KEYS, SWITCHER_RECORD, CHORD_ROWS, pressOf, recordable } from "../keys/chords";
import { KeyChip } from "../keys/KeyChip";
import { checkRecorded, isModifier, shortcutsWith } from "../settings/shortcutRules";
import { saveAppSettings } from "../settings/preferences";
import { useTodoList } from "../todos/todoList";
import { Icon } from "../ink/Icon";
import { PAD_ICON } from "../shelf/frame";
import { usePadList } from "../pads/padList";
import { KeyHint } from "../keys/KeyHint";
import { revealTerminal } from "../bubbles/places";
import { entriesOf, itemsMatching, matching, userActionsOf, USER_PREFIX, type Entry } from "./entries";
import type { ToastQueue } from "../toasts/queue";
import { strandedSwitcherKeys } from "./strandedKeys";
import { createTextSearch } from "./textSearch";
import { chooseHit, FoundRow, openItem, SearchStatus, untitledHits } from "./foundHits";
import "./styles.css";

/** How the Switcher closes decides where focus goes: Escape restores the opener; a chosen row, a dismissal, another modal or a made Workstream goes to the pane (a Terminal's bubble when one was chosen); a Todo or Pad opens its own item; an action keeps the focus its run took, and one that took none leaves focus alone, since its reply may still take it and a return to the opener would end that request. */
type Closing = { kind: "restore" } | { kind: "item" } | { kind: "action"; focus: HTMLElement | null } | { kind: "pane"; terminal: string | null };

/** ui-sdk takes "none" as no focus move; a function that returns null falls back to the trigger, so an action that moved focus elsewhere says "none". */
const finalFocusOption = (closing: Closing) => closing.kind === "action" && !closing.focus?.isConnected ? "none" as const : () => finalFocus(closing);

const finalFocus = (closing: Closing): HTMLElement | null => {
  if (closing.kind === "action") return closing.focus?.isConnected ? closing.focus : null;

  if (closing.kind !== "pane") return null;

  if (closing.terminal !== null) return focusTarget(`bubble.${closing.terminal}`) ?? null;

  return focusTarget("thread.composer") ?? focusTarget("pane.terminal") ?? null;
};

const ownerOf = (entry: Entry): string | undefined => "owner" in entry ? entry.owner : undefined;

/** U529, U530: leader `K` opens a filter field over the centre pane listing every row by name; `⏎` selects the highlighted one as a click does. `onFailure` gets a failed selection's message; `onOpen` runs as it opens, so an overlaid Shelf can close and leave no scrim over it. */
export const Switcher = (props: { onFailure: (message: string | null) => void; onOpen: () => void; notify?: ToastQueue["notify"] | undefined }) => {
  const { app, events, rail, project, drafts, drawer, padCentre } = useConnectedProject();
  const todos = useTodoList();
  const pads = usePadList();
  const [open, setOpen] = createSignal(false);
  const [dispatching, setDispatching] = createSignal(false);
  trackSurface(open);

  const destination = { surface: "switcher", object: project.path, recipient: null };

  const current = () => drafts.list().filter((draft) => draft.destination.surface === destination.surface
    && draft.destination.object === destination.object && draft.destination.recipient === null).at(-1);

  const retentionProblem = createMemo(() => {
    const problem = drafts.problem();

    return problem && (problem.destination === null || problem.destination.surface === destination.surface) ? problem : null;
  });

  // The draft this mount starts from, read once.
  const retained = untrack(current);
  const restored = v.safeParse(v.string(), retained?.value.query);
  const [text, setText] = createSignal(restored.success ? restored.output : "");
  const feedback = createCopyFeedback();
  const copied = feedback.copied;
  createEffect(createMemo(() => JSON.stringify([text(), current()?.revision])), feedback.reset);
  const [copyFailure, setCopyFailure] = createSignal<{ revision: string | null } | null>(null);
  const [highlighted, setHighlighted] = createSignal<string | null>(null);
  let restoring = false;
  let savedSelection = retained?.selection ?? null;
  let input: HTMLInputElement | undefined;
  const [panel, setPanel] = createSignal<HTMLElement>();

  // Where focus goes when the Switcher closes; only Escape leaves it to the Dialog's return to the opener.
  let closing: Closing = { kind: "restore" };

  const [opening, setOpening] = createSignal<{ selected: string | null; actions: ReturnType<typeof captureActions> }>({ selected: null, actions: [] });

  const openingSurvives = () => rail.selected() === opening().selected
    && (opening().selected === null || rail.nodes.some((node) => node.id === opening().selected));

  const actions = createMemo(() => openingSurvives() ? opening().actions.filter((action) => action.available()) : []);

  const entries = createMemo(() => entriesOf(rail.nodes, rail.terminals()));

  const items = createMemo(() => itemsMatching(rail.nodes, todos.all(), pads.pads(), text()));

  const [asked, setAsked] = createSignal(false), [gone, setGone] = createSignal<string | null>(null); // U7707a, U7707c: the Daemon's text matches are asked per query while open; one restored on opening is not asked again (U2773a), one typed or given to the leader is.
  const search = createTextSearch(app, () => open() && asked() ? text() : null);
  const found = createMemo(() => untitledHits(search.hits(), items()));
  const byValue = createMemo(() => new Map([...entries(), ...items(), ...found()].map(entry => [entry.value, entry])));

  // UA9: the Daemon's User actions, read when the Project connects and on each `action.userChanged`, so opening calls nothing; a failed read shows none and says nothing (UA12).
  const answer = createReply(() => true, (): Promise<ActionRow[]> => app.rpc("action.userList", null).catch((): ActionRow[] => []));

  // UA13: a superseded reply is ignored, so each event's read is the one that lands.
  onCleanup(events.subscribe(event => { if (event.name === "action.userChanged") answer.refetch(); }));
  const userActions = createMemo(() => userActionsOf(answer.reply() ?? []));

  const shown = createMemo(() => [
    ...matching(entries(), text()),
    ...items(),
    ...matching([...actions(), ...userActions()], text()),
    ...found(),
  ]);

  /** U5240c: the highlighted row when it is a command that can take a new key (U5240d). */
  const highlightedCommand = createMemo(() => {
    const action = actions().find(candidate => candidate.value === highlighted());
    const chord = action && !action.value.startsWith("action:leader") ? CHORD_ROWS.find(row => row.name === action.name) : undefined;

    return action && chord && recordable(chord) && shown().some(entry => entry.value === action.value) ? action : undefined;
  });

  const [nameFocused, setNameFocused] = createSignal(false);
  const [recording, setRecording] = createSignal<string | null>(null);
  const [refusal, setRefusal] = createSignal<{ value: string; cause: string } | null>(null);
  const canRecord = () => nameFocused() && recording() === null && highlightedCommand() !== undefined;

  const footer = () => recording() !== null ? [{ keys: SWITCHER_KEYS.close, label: copy.footerCancel }] : [
    { keys: SWITCHER_KEYS.move, label: copy.footerMove }, { keys: SWITCHER_KEYS.choose, label: copy.footerChoose }, { keys: SWITCHER_KEYS.close, label: copy.footerClose },
    ...(canRecord() ? [{ keys: SWITCHER_KEYS.record, label: copy.footerRecord }] : []),
  ];

  /** The key a command shows: its live row, so a key just saved shows at once. */
  const keysOf = (action: { value: string; name: string; keys: KeyText }) => action.value.startsWith("action:leader") ? action.keys : CHORD_ROWS.find(row => row.name === action.name)?.keys ?? action.keys;

  createEffect(() => [shown(), highlighted()] as const, ([list, value]) => {
    if (!list.some((entry) => entry.value === value)) setHighlighted(list[0]?.value ?? null);
  });

  const retain = (): void => {
    if (!open() || restoring) return;

    const previous = current();

    const selection = input ? {
      start: input.selectionStart ?? 0, end: input.selectionEnd ?? 0, direction: input.selectionDirection ?? "none",
    } : previous?.selection ?? null;

    if ((!previous && text() === "") || (previous?.value.query === text() && JSON.stringify(previous.selection) === JSON.stringify(selection))) return;

    if (previous?.value.query === text()) drafts.setSelection(previous.revision, selection);
    else drafts.edit(destination, { query: text() }, selection, "ordinary");
  };

  onCleanup(() => { if (open()) retain(); });

  const restoreQueryFocus = (): void => {
    const selection = input ? [input.selectionStart, input.selectionEnd, input.selectionDirection ?? "none"] as const : null;

    // Let removal of the pressed button finish before returning the native caret.
    queueFocus(() => {
      if (!open() || !input?.isConnected) return;
      input.focus();

      if (selection) input.setSelectionRange(...selection);
    });
  };

  const retentionLine = dismissable(() => retentionProblem() ? copy.switcherRetentionFailure(retentionProblem()!.operation, project.name) : null);

  const restoreFocusOnRemoval = () => {
    let element: HTMLElement | undefined;

    onCleanup(() => {
      // Removing a focused recovery action must leave the query ready for typing.
      if (element?.contains(document.activeElement)) restoreQueryFocus();
    });

    return (node: HTMLElement): void => { element = node; };
  };

  createEffect(retentionProblem, (problem, previous) => {
    if (!problem && previous) restoreQueryFocus();
  }, { defer: true });

  createEffect(() => [copyFailure(), current()?.revision ?? null] as const, ([failure, revision]) => {
    if (failure && failure.revision !== revision) setCopyFailure(null);
  });

  const copyQuery = () => {
    const revision = current()?.revision ?? null;

    const query = text();

    return feedback.run(() => writeText(app, query), () => {
      if (revision === (current()?.revision ?? null)) setCopyFailure(null);
    }, () => {
      if (revision === (current()?.revision ?? null)) setCopyFailure({ revision });
    });
  };

  const close = (how: Closing): void => {
    retain();
    closing = how;
    setOpen(false);
  };

  const choose = (entry: Entry): void => {
    if (entry.kind === "found") return chooseHit(entry.hit, { connected: { drawer, padCentre, project, rail }, closeWith: close, onFailure: props.onFailure, gone: setGone });

    // The chosen row's pane mounts before the Dialog asks `finalFocus` where focus goes.
    if (entry.kind === "node") {
      rail.select(entry.node.id);
      flush();
    }

    close(entry.kind === "todo" || entry.kind === "pad" ? { kind: "item" } : { kind: "pane", terminal: entry.kind === "terminal" ? entry.terminal.id : null });
    props.onFailure(null);

    // U5240b: the Switcher has closed; the item opens as a click on its row does.
    if (entry.kind === "todo") return openItem({ drawer, padCentre, project }, "todo", String(entry.todo.id));

    if (entry.kind === "pad") return openItem({ drawer, padCentre, project }, "pad", entry.pad.name);

    if (entry.kind === "terminal") revealTerminal(rail, project.path, entry.terminal);
  };

  const [making, setMaking] = createSignal(false), [makeFailure, setMakeFailure] = createSignal<string | null>(null);
  // An invalidated captured action must never turn its query into a create request.
  const makeName = () => openingSurvives() && shown().length === 0 && matching(opening().actions, text()).length === 0 ? text().trim() : "";

  createEffect(text, () => { setMakeFailure(null); setGone(null); }, { defer: true });

  /** U5241a: a query nothing matches names a new Workstream; the Switcher closes once the Daemon made it. */
  const make = async (): Promise<void> => {
    const name = makeName();

    if (name === "" || making()) return;
    setMaking(true);
    setMakeFailure(null);

    try {
      const failure = await rail.createNamedWorkstream(name);

      if (failure !== null) setMakeFailure(failure);
      else if (open()) { props.onFailure(null); close({ kind: "pane", terminal: null }); }
    } finally { setMaking(false); }
  };

  /** UA10, UA11: runs the User action once by name, with no argument; a refusal raises one Toast carrying its label and cause. */
  const runUserAction = (entry: Entry): void => {
    const name = entry.value.slice(USER_PREFIX.length);

    close({ kind: "action", focus: null });
    props.onFailure(null);
    app.rpc("action.run", { name, args: [] }).catch((failure: RpcError) => {
      props.notify?.({ key: `${USER_PREFIX}${name}`, item: `${USER_PREFIX}${name}`, project: project.path, kind: "error", name: entry.label, line: failure.message, selected: false, open: () => null });
    });
  };

  const chooseValue = (value: string | null): void => {
    const user = userActions().find(candidate => candidate.value === value);

    if (user) return runUserAction(user);

    const action = opening().actions.find((candidate) => candidate.value === value);

    if (action) {
      if (!openingSurvives() || !action.available()) return;
      // Release modal ownership before invoking native/modal actions, while their
      // originating surface and captured owner are still mounted.
      closing = { kind: "action", focus: null };
      setDispatching(true);
      // The modal layer's `active` reads `dispatching`, so it must be released before the action asks whether a modal is open.
      flush();

      try { action.run(); }
      finally {
        close(closing);
        setDispatching(false);
        const target = closing.kind === "action" ? closing.focus : null;

        if (target) queueFocus(() => { if (target.isConnected) target.focus(); });
      }

      return;
    }

    const entry = [...matching(entries(), text()), ...items(), ...found()].find((candidate) => candidate.value === value);

    if (entry) choose(entry);
  };

  createEffect(createMemo(() => open() && !dispatching() && panel() !== undefined && modalOutside(panel())), outside => { if (outside) untrack(() => close({ kind: "pane", terminal: null })); });

  let openingFocus = captureFocus();

  const show = (query?: string): void => {
    if (modalOpen()) return;
    closing = { kind: "restore" };
    openingFocus = captureFocus(true);
    setOpening({ selected: rail.selected(), actions: captureActions(document.activeElement).filter(action => action.searchable) });
    props.onOpen();
    setRecording(null);
    setRefusal(null);
    savedSelection = query === undefined ? current()?.selection ?? null : null;
    restoring = true;

    setAsked(query !== undefined);

    if (query !== undefined) setText(query);
    setOpen(true);
  };

  registerKeys({ kind: "leader" }, [{ action: LEADER["leader.row"], searchable: false, capture: () => ({ available: () => !open() && !modalOpen(), invoke: args => show(args?.query === undefined ? undefined : String(args.query)) }) }]);
  // U5240a: the direct chord opens from anywhere, a focused Terminal included; the open Switcher's layer closes it again.
  registerKeys({ kind: "app" }, [{ action: CHORDS["switcher.open"], searchable: false, capture: () => ({ available: () => !open() && !modalOpen(), invoke: () => show() }) }]);

  const switcherScope = { kind: "layer", element: panel, active: () => open() && !dispatching(), modal: true } as const;

  registerKeys(switcherScope, [
    { chords: SWITCHER_CLOSE, run: () => close({ kind: "restore" }) },
    { chords: ["[Control]+[Alt]+[Meta]+[Shift]+(.+)"], when: event => pressOf(event) === CHORDS["switcher.open"]?.presses[0], run: event => { if (!event.repeat) close({ kind: "restore" }); } },
    { chords: SWITCHER_RECORD, when: canRecord, run: () => { setRefusal(null); setRecording(highlightedCommand()!.value); } },
    ...strandedSwitcherKeys({ panel, recording, values: () => shown().map(entry => entry.value), highlighted, highlight: setHighlighted, choose: chooseValue, focusInput: () => input?.focus() }),
  ]);

  // U5240d: recording is a modal layer of its own, so no other chord runs and nothing reaches a Terminal; it ends with the layer.
  registerKeys({ kind: "layer", element: panel, active: () => recording() !== null, modal: true, parent: switcherScope }, [
    { chords: ["Escape"], run: () => { setRecording(null); setRefusal(null); } },
    { chords: ["[Control]+[Alt]+[Meta]+[Shift]+(.+)"], when: event => !isModifier(event), run: event => {
      const value = recording();
      const action = actions().find(candidate => candidate.value === value);

      if (!action) return;

      const checked = checkRecorded(action.name, event);

      if ("refusal" in checked) {
        setRefusal({ value: action.value, cause: checked.refusal });

        return;
      }

      void saveAppSettings({ shortcuts: shortcutsWith(action.name, checked.press) }).then(failure => {
        if (failure) setRefusal({ value: action.value, cause: failure });
        else { setRefusal(null); setRecording(null); }
      });
    } },
  ]);

  const entryRow = (entry: Entry) => entry.kind === "found" ? <FoundRow hit={entry.hit} nodes={rail.nodes} /> : <span class="switcher-row">
    <Show when={entry.kind === "node" && isDoor(entry.node) && entry.node.status} fallback={entry.kind === "todo" ? <KindGlyph kind={entry.todo.blocked ? "blocked" : "idle"} decorative /> : entry.kind === "pad" ? <Icon name={PAD_ICON} /> : <span class="switcher-mark" />}>{(status) => <KindGlyph kind={shownKind(status(), entry.kind === "node" && rail.dismissed(entry.node))} decorative />}</Show>
    <Show when={entry.kind === "todo" || entry.kind === "pad"}><span class="switcher-kind">{entry.kind === "todo" ? copy.kindTodo : copy.kindPad}</span></Show>
    <span class="switcher-name">{entry.label}</span>
    <Show when={ownerOf(entry)}><span class="switcher-owner">{ownerOf(entry)}</span></Show>
    <Show when={entry.kind === "node" && !rail.dismissed(entry.node)}><Show when={errorCause(entry.kind === "node" && isDoor(entry.node) ? entry.node.status : undefined, false)}>{cause => <Line label={cause()} />}</Show></Show>
  </span>;

  return (
    <Dialog open={open()} modal="trap-focus" closeOnOutsidePress onOpenChange={isOpen => { if (!isOpen) close({ kind: "restore" }); }}>
      <DialogContent class="switcher" aria-label={copy.switcherLabel} initialFocus={() => openingFocus.target(() => input)} finalFocus={finalFocusOption(closing)} ref={setPanel}>
        <Combobox.Root autoFocus={false} focusScope={panel} onDismiss={() => close({ kind: "pane", terminal: null })} initialFocus={openingFocus} inputValue={text()} inputRef={(element) => {
          input = element;
        }} inputEvents={{ // Only native edits replace recovery text.
          input: () => {
            restoring = false;
            setAsked(true);
            setText(input?.value ?? text());
            // `retain` reads the query just typed.
            flush();
            retain();
          },
          select: retain,
          focus: () => {
            setNameFocused(true);

            if (!restoring || !input) return;
            restoring = false;

            // The field takes the retained caret as it gains focus: ui-sdk's input fires no native select event to restore it.
            if (savedSelection) input.setSelectionRange(savedSelection.start, savedSelection.end, savedSelection.direction);
          },
          keydown: event => {
            if (event.key !== "Enter" || event.isComposing || event.metaKey || event.ctrlKey || event.altKey || makeName() === "") return;
            event.preventDefault(); void make();
          },
          keyup: retain,
          pointerup: retain,
          blur: (event) => {
            setNameFocused(false);

            // The focus trap can retain focus until the selecting Combobox batch ends.
            // Keep only the focus destination requested by this synchronous action.
            if (dispatching() && event.relatedTarget instanceof HTMLElement && !panel()?.contains(event.relatedTarget) && closing.kind === "action") closing = { kind: "action", focus: event.relatedTarget };

            // A recovery action must run before blur can retry storage and remove its target.
            if (event.relatedTarget instanceof Element && event.relatedTarget.closest(".switcher .mounted-line")) return;
            retain();
          },
        }} items={shown()} contentRow={item => !item.value.startsWith("action:")} group={(item) => item.value.startsWith("action:") ? copy.switcherActions : item.value.startsWith("found:") ? copy.textMatches : undefined} highlightedValue={highlighted()} onHighlightChange={setHighlighted} onInput={() => {}}
          onSelect={(value) => chooseValue(value)}
          label={copy.switcherLabel} placeholder={copy.switcherPlaceholder} empty={search.awaiting() ? null : makeName() === "" ? copy.noMatch : <>{copy.makeWorkstream} {copy.workstreamName(makeName())} <KeyChip keys={SWITCHER_KEYS.choose} /></>}
          row={(item) => {
            const action = actions().find((candidate) => candidate.value === item.value);
            const entry = byValue().get(item.value);

            if (action) return <>
              <Show when={recording() === action.value} fallback={<KeyHint class="switcher-action" labelClass="switcher-name" chipAfter keys={keysOf(action)}>{action.label}</KeyHint>}>
                <span class="switcher-action key-hint"><span class="switcher-name">{action.label}</span> <span class="switcher-recording">{copy.pressAKey}</span></span>
              </Show>
            </>;

            if (!entry && item.value.startsWith(USER_PREFIX)) return <span class="switcher-action key-hint"><span class="switcher-name">{item.label}</span></span>;

            if (!entry) return null;

            return entryRow(entry);
          }} />
        <SearchStatus search={search} />
        <StatusNote text={gone() !== null && copy.agentGone} live="polite" />
        <DialogFailure message={makeFailure()} dismiss={() => setMakeFailure(null)} />
        <p class="switcher-footer"><For each={footer()}>{key => <span class="switcher-footer-key"><KeyChip keys={key.keys} /> {key.label}</span>}</For></p>
        <DialogFailure message={retentionLine.message()} dismiss={() => { retentionLine.dismiss(); restoreQueryFocus(); }} recover={{ run: () => { drafts.retry(); }, label: copy.retryStorage }} action={<>
          <Show when={text() !== "" && !copyFailure()}>
            <BusyButton kind="quiet" ref={restoreFocusOnRemoval()} busyLabel={copy.copying} onClick={copyQuery}>{copied() ? copy.queryCopied : copy.copyQuery}</BusyButton>
          </Show>
          <Show when={text() !== ""}>
            <button data-button="quiet" ref={restoreFocusOnRemoval()} onClick={() => {
              const draft = current();

              if (draft) drafts.discard(draft.revision);
              setText("");
            }}>{copy.discardQuery}</button>
          </Show>
        </>} />
        <DialogFailure message={copyFailure() ? copy.switcherCopyFailure : null} dismiss={() => { setCopyFailure(null); restoreQueryFocus(); }} action={<>
          <BusyButton kind="quiet" ref={restoreFocusOnRemoval()} busyLabel={copy.copying} onClick={copyQuery}>{copied() ? copy.queryCopied : copy.copyQuery}</BusyButton>
        </>} />
        <Show when={refusal()}>{shown => <DialogFailure message={shown().cause} dismiss={() => { setRefusal(null); restoreQueryFocus(); }} />}</Show>
      </DialogContent>
    </Dialog>
  );
};
