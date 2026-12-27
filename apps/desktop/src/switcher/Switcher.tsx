import { Dialog, DialogBackdrop, DialogContent } from "@ui-sdk/solid/dialog";
import { Command, CommandInput, CommandItem, CommandList } from "@ui-sdk/solid/command";
import { captureFocus, focusTarget, queueFocus } from "../keys/focus";
import { dismissable } from "../ink/recovery";
import { DialogFailure } from "../ink/MountedLine";
import { makeEventListener } from "@solid-primitives/event-listener";
import { createEffect, createMemo, createSignal, flush, For, onCleanup, Show, untrack } from "solid-js";
import * as v from "valibot";
import type { RpcError } from "../app/seam";
import type { ActionRow } from "@contracts/action/ActionRow";
import { createReply } from "../state/read";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { trackSurface } from "../ui/openSurfaces";
import { useConnectedProject } from "../state/connectedProject";
import { captureActions, modalOutside, modalOpen, registerKeys, type CapturedAction } from "../keys/registry";
import { CHORDS, LEADER, SWITCHER_CLOSE, SWITCHER_KEYS, SWITCHER_RECORD, CHORD_ROWS, pressOf, recordable } from "../keys/chords";
import { KeyChip } from "../keys/KeyChip";
import { checkRecorded, isModifier, shortcutsWith } from "../settings/shortcutRules";
import { saveAppSettings } from "../settings/preferences";
import { useTodoList } from "../todos/todoList";
import { usePadList } from "../pads/padList";
import { actionThings, NEAR_ROWS, nodeThings, openingRows, padThings, rowsFound, rowsNamed, rowsNear, terminalThings, todoThings, type Row, type Thing } from "./entries";
import type { ToastQueue } from "../toasts/queue";
import { strandedSwitcherKeys } from "./strandedKeys";
import { createTextSearch, SHOWN_HITS } from "./textSearch";
import { createDraftField } from "../state/draftField";
import { openRemoved, openThing } from "./openings";
import { SearchRow } from "./SearchRow";
import { namesHolding } from "./names";
import { createLeaving, moveFocus } from "./leaving";
import { createQueryCopy } from "./queryCopy";
import "./styles.css";

type Closing = { kind: "restore" } | { kind: "action"; focus: HTMLElement | null } | { kind: "item" } | { kind: "pane"; terminal: string | null };

const ROWS_DRAWN = 14;

const rowsAbove = (list: HTMLElement): number => {
  const height = list.querySelector<HTMLElement>("[role=option]")?.offsetHeight ?? 0;

  return height === 0 ? 0 : Math.ceil(list.scrollTop / height);
};

const closingOn = (thing: Thing): Closing => {
  if (thing.kind === "node") return { kind: "pane", terminal: null };

  if (thing.kind === "terminal") return { kind: "pane", terminal: thing.terminal.id };

  return { kind: thing.kind === "user" ? "restore" : "item" };
};

const finalFocus = (closing: Closing): HTMLElement | null => {
  if (closing.kind === "action") return captureFocus().target(() => closing.focus?.isConnected ? closing.focus : null);

  if (closing.kind !== "pane") return null;

  if (closing.terminal !== null) return focusTarget(`bubble.${closing.terminal}`) ?? null;

  return focusTarget("thread.composer") ?? focusTarget("pane.terminal") ?? null;
};

const inOrderShown = (shown: readonly Row[], rows: readonly Row[]): Row[] => {
  const current = new Map(rows.map(row => [row.value, row]));

  const kept = shown.flatMap(({ value }) => {
    const row = current.get(value);

    current.delete(value);

    return row ? [row] : [];
  });

  return [...kept, ...current.values()];
};

const focusOnRemoval = (focus: () => void) => {
  let element: HTMLElement | undefined;

  onCleanup(() => {
    if (element?.contains(document.activeElement)) focus();
  });

  return (node: HTMLElement): void => { element = node; };
};

const runUserAction = ({ app, project }: ReturnType<typeof useConnectedProject>, { name, label }: Extract<Thing, { kind: "user" }>, notify: ToastQueue["notify"] | undefined): void => {
  app.rpc("action.run", { name, args: [] }).catch((failure: RpcError) => {
    const key = `action:user:${name}`;

    notify?.({ key, item: key, project: project.path, kind: "error", name: label, line: failure.message, selected: false, open: () => null });
  });
};

export const Switcher = (props: { onFailure: (message: string | null) => void; onOpen: () => void; notify?: ToastQueue["notify"] | undefined }) => {
  const connected = useConnectedProject();
  const { app, events, rail, project, drafts } = connected;
  const todos = useTodoList();
  const pads = usePadList();
  const [open, setOpen] = createSignal(false);
  const leave = createLeaving(() => { finish(closing); flush(); });
  const leaving = leave.leaving;
  const mounted = () => open() || leaving();
  trackSurface(open);

  const destination = { surface: "switcher", object: project.path, recipient: null };

  const field = createDraftField(drafts, destination, v.object({ query: v.string() }));
  const current = field.draft;

  const retentionProblem = createMemo(() => {
    const problem = drafts.problem();

    return problem && (problem.destination === null || problem.destination.surface === destination.surface) ? problem : null;
  });

  const restored = v.safeParse(v.string(), untrack(current)?.value.query);
  const [text, setText] = createSignal(restored.success ? restored.output : "");
  const { copied, copyFailure, dismissCopyFailure, copyQuery } = createQueryCopy(app, text, () => current()?.revision ?? null);
  const [moved, setMoved] = createSignal<string | null>(null);
  const [panel, setPanel] = createSignal<HTMLElement>();
  let input: HTMLInputElement | undefined;
  let list: HTMLElement | undefined;
  let closing: Closing = { kind: "restore" };
  let chooseWhenFound = false;
  let selectOnFocus = false;
  let openedFrom: Element | null = null;
  const [dispatching, setDispatching] = createSignal(false);

  const [opening, setOpening] = createSignal<{ selected: string | null; covered: boolean; actions: CapturedAction[] }>({ selected: null, covered: false, actions: [] });

  const openingSurvives = () => rail.selected() === opening().selected
    && (opening().selected === null || rail.nodes.some((node) => node.id === opening().selected));

  const answer = createReply(() => true, (): Promise<ActionRow[]> => app.rpc("action.userList", null).catch((): ActionRow[] => []));

  onCleanup(events.subscribe(event => { if (event.name === "action.userChanged") answer.refetch(); }));

  const actions = createMemo(() => openingSurvives() ? opening().actions.filter(action => action.available()) : []);

  const things = createMemo((): Thing[] => mounted() ? [
    ...nodeThings(rail.nodes),
    ...terminalThings(rail.nodes, rail.terminals()),
    ...padThings(rail.nodes, pads.pads()),
    ...todoThings(todos.all()),
    ...actionThings(actions(), answer.reply() ?? []),
  ] : []);

  const thingsByValue = createMemo(() => new Map(things().map(thing => [thing.value, thing])));

  const textSearch = createTextSearch(app, { keepsPlaces: () => moved() !== null, answer: () => {
    flush();

    if (!chooseWhenFound || textSearch.search().state === "asking") return;
    chooseWhenFound = false;

    if (!rows().some(row => row.kind === "make" || row.kind === "retry")) choose(rows()[0]);
  } });

  const search = textSearch.search;

  const named = createMemo((last: { query: string; rows: Row[] } | undefined) => {
    const query = text().trim();
    const next = !mounted() ? [] : query === "" ? openingRows(rail.nodes, opening().covered ? null : opening().selected) : rowsNamed(things(), query);

    return { query, rows: last?.query === query ? inOrderShown(last.rows, next) : next };
  });

  const makeName = () => openingSurvives() && namesHolding(actionThings(opening().actions, []), text()).length === 0 ? text().trim() : "";

  const rows = createMemo((): Row[] => {
    const names = named().rows;
    const { query, state, hits, loose } = search();

    if (query === "" || query !== named().query) return names;

    const below = (above: readonly Row[]) => [...above, ...rowsFound(hits, thingsByValue(), new Set(above.map(row => row.value)))];

    if (state === "failed") return [...below(names), { kind: "retry", value: "retry", label: copy.searchFailed }];

    if (names.length > 0 || state === "asking" || !loose) return below(names);

    const name = makeName();

    return [...below(rowsNear(things(), query)).slice(0, NEAR_ROWS), ...(name === "" ? [] : [{ kind: "make" as const, value: "make", label: copy.makeWorkstream(name) }])];
  });

  const [scrolled, setScrolled] = createSignal(0);

  const drawn = createMemo(() => rows().slice(0, Math.max(scrolled(), rows().findIndex(row => row.value === moved())) + ROWS_DRAWN));

  const highlighted = createMemo((): string | null => {
    if (rows().some(row => row.value === moved())) return moved();

    return search().state === "asking" && named().rows.length === 0 ? null : rows()[0]?.value ?? null;
  });

  const step = (by: 1 | -1): void => {
    const values = rows().map(row => row.value);
    const next = values[Math.min(values.length - 1, Math.max(0, values.findIndex(value => value === highlighted()) + by))];

    if (next !== undefined) setMoved(next);
  };

  const highlightedAction = createMemo(() => {
    const value = highlighted();
    const thing = value === null ? undefined : thingsByValue().get(value);

    return thing?.kind === "action" ? thing.action : undefined;
  });

  const [recording, setRecording] = createSignal<string | null>(null);
  const [refusal, setRefusal] = createSignal<string | null>(null);

  const canRecord = () => {
    const action = highlightedAction();
    const chord = action && !action.value.startsWith("action:leader") ? CHORD_ROWS.find(row => row.name === action.name) : undefined;

    return recording() === null && chord !== undefined && recordable(chord);
  };

  const note = () => search().slow ? copy.searching : search().more ? copy.firstFound(SHOWN_HITS) : "";

  const retain = (): void => {
    if (!current() && text() === "") return;
    field.save();
    field.keep({ query: text() }, null);
  };

  const type = (query: string): void => {
    chooseWhenFound = false;
    setText(query);
    setMoved(null);
    setRecording(null);
    setRefusal(null);

    if (scrolled() > 0 && list) list.scrollTop = 0;
    setScrolled(0);
    textSearch.ask(query);
    flush();
  };

  const focusInput = (): void => queueFocus(() => { if (untrack(open) && input?.isConnected) input.focus(); });

  const retentionCause = createMemo(() => {
    const problem = retentionProblem();

    return problem ? copy.switcherRetentionFailure(problem.operation, project.name) : null;
  });

  const retentionLine = dismissable(retentionCause);

  createEffect(retentionProblem, (problem, previous) => {
    if (!problem && previous) focusInput();
  }, { defer: true });

  const discardQuery = () => {
    const discarded = field.discard();

    type("");

    return discarded;
  };

  const close = (how: Closing): void => {
    leave.stop();
    closing = how;
    chooseWhenFound = false;
    textSearch.stop();
    setOpen(false);
    flush();
  };

  const finish = (how: Closing): void => {
    close(how);
    void field.discard();
    setText("");
    props.onFailure(null);
  };

  const leaveFor = (thing: Extract<Thing, { kind: "node" | "terminal" }>): void => {
    closing = closingOn(thing);
    openThing(connected, thing);
    setOpen(false);
    leave.begin();
    moveFocus(input, finalFocus(closing));
  };

  const [making, setMaking] = createSignal(false), [makeFailure, setMakeFailure] = createSignal<string | null>(null);

  createEffect(text, () => { setMakeFailure(null); }, { defer: true });

  const make = async (): Promise<void> => {
    const name = makeName();

    if (name === "" || making()) return;
    setMaking(true);
    setMakeFailure(null);

    try {
      const failure = await rail.createNamedWorkstream(name);

      if (failure !== null) setMakeFailure(failure);
      else if (open()) finish({ kind: "pane", terminal: null });
    } finally { setMaking(false); }
  };

  const choose = (row: Row | undefined): void => {
    if (row === undefined) return;

    if (row.kind === "make") return void make();

    if (row.kind === "retry") return textSearch.retry();

    if (row.kind === "gone") {
      finish({ kind: "item" });

      return openRemoved(connected, row.hit);
    }

    const { thing } = row;

    if (thing.kind === "action") return runAction(thing.action);

    if (thing.kind === "node" || thing.kind === "terminal") return leaveFor(thing);

    finish(closingOn(thing));

    if (thing.kind === "user") runUserAction(connected, thing, props.notify);
    else openThing(connected, thing);
  };

  const runAction = (action: CapturedAction): void => {
    if (!openingSurvives() || !action.available()) return;
    closing = { kind: "action", focus: openedFrom instanceof HTMLElement ? openedFrom : null };
    setDispatching(true);
    flush();

    try { action.run(); } finally {
      finish(closing);
      setDispatching(false);
    }
  };

  const chooseValue = (value: string | null): void => choose(rows().find(row => row.value === value));

  createEffect(createMemo(() => open() && !dispatching() && panel() !== undefined && modalOutside(panel())), outside => { if (outside) untrack(() => close({ kind: "pane", terminal: null })); });

  makeEventListener(document, "focusin", event => {
    if (!open() || !(event.target instanceof HTMLElement) || panel()?.contains(event.target) !== false) return;

    if (dispatching()) closing = { kind: "action", focus: event.target };
    else if (event.relatedTarget instanceof HTMLElement && panel()?.contains(event.relatedTarget)) event.relatedTarget.focus({ preventScroll: true });
    else close({ kind: "pane", terminal: null });
  });

  let openingFocus = captureFocus();

  const show = (query?: string): void => {
    if (modalOpen()) return;
    leave.end();
    closing = { kind: "restore" };
    selectOnFocus = true;
    openedFrom = document.activeElement;
    openingFocus = captureFocus(true);
    setOpening({ selected: rail.selected(), covered: connected.settingsView.open() || focusTarget("rail.region")?.closest("[inert], .window[data-main-area]") != null, actions: captureActions(document.activeElement).filter(action => action.searchable) });
    props.onOpen();
    setOpen(true);
    type(query ?? text());
  };

  registerKeys({ kind: "leader" }, [{ action: LEADER["leader.row"], searchable: false, capture: () => ({ available: () => !open() && !modalOpen(), invoke: args => show(args?.query === undefined ? undefined : String(args.query)) }) }]);
  registerKeys({ kind: "app" }, [{ action: CHORDS["switcher.open"], searchable: false, capture: () => ({ available: () => !open() && !modalOpen(), invoke: () => show() }) }]);

  const switcherScope = { kind: "layer", element: panel, active: () => open() && !dispatching(), modal: true } as const;

  registerKeys(switcherScope, [
    { chords: SWITCHER_CLOSE, run: () => close({ kind: "restore" }) },
    { chords: ["[Control]+[Alt]+[Meta]+[Shift]+(.+)"], when: event => pressOf(event) === CHORDS["switcher.open"]?.presses[0], run: event => { if (!event.repeat) close({ kind: "restore" }); } },
    { chords: SWITCHER_RECORD, when: canRecord, run: () => { setRefusal(null); setRecording(highlighted()); } },
    { chords: ["[Alt]+[Meta]+ArrowDown", "[Alt]+[Meta]+ArrowUp"], when: event => event.altKey || event.metaKey, run: event => step(event.key === "ArrowDown" ? 1 : -1) },
    ...strandedSwitcherKeys({ panel, recording, highlighted, step, choose: chooseValue, focusInput: () => input?.focus() }),
  ]);

  registerKeys({ kind: "layer", element: panel, active: () => recording() !== null, modal: true, parent: switcherScope }, [
    { chords: ["Escape"], run: () => { setRecording(null); setRefusal(null); } },
    { chords: ["[Control]+[Alt]+[Meta]+[Shift]+(.+)"], when: event => !isModifier(event), run: event => {
      const action = highlightedAction();

      if (!action) return;

      const checked = checkRecorded(action.name, event);

      if ("refusal" in checked) return void setRefusal(checked.refusal);

      void saveAppSettings({ shortcuts: shortcutsWith(action.name, checked.press) }).then(failure => {
        setRefusal(failure);

        if (!failure) setRecording(null);
      });
    } },
  ]);

  return (
    <Dialog open={mounted()} modal={leaving() ? false : "trap-focus"} closeOnOutsidePress onOpenChange={isOpen => { if (!isOpen && open()) close({ kind: "restore" }); }}>
      <DialogBackdrop class={leaving() ? "switcher-leaving" : "switcher-backdrop"} />
      <DialogContent class={leaving() ? "switcher-leaving" : "switcher switcher-search"} render={attrs => <div {...attrs} role={leaving() ? "none" : "dialog"} />} aria-modal={dispatching() || leaving() ? undefined : "true"} aria-label={copy.search} initialFocus={() => openingFocus.target(() => input)} finalFocus={() => finalFocus(closing)} ref={setPanel} onMouseDown={event => {
        if (event.target instanceof Element && !event.target.closest("input, button")) event.preventDefault();
      }}>
        <Command class="app-combobox" value={highlighted()} filter={false} loop={false} query={text()} onAction={chooseValue}
          onValueChange={(value, details) => {
            const still = details.reason === "item-hover" && details.event instanceof MouseEvent && !details.event.movementX && !details.event.movementY;

            if (recording() !== null || still || details.reason !== "item-hover" && details.reason !== "list-navigation") details.cancel();
            else setMoved(value);
          }}
          onQueryChange={(query, details) => {
            if (details.reason === "escape-key") return details.cancel();
            type(query);
            retain();
          }}>
          <CommandInput class="app-combobox-input" aria-label={copy.search} placeholder={copy.search} dir="auto" spellcheck="false" autocorrect="off" autocapitalize="off"
            onFocus={() => { if (selectOnFocus) input?.select(); selectOnFocus = false; }}
            onKeyDown={event => {
              if (event.key === "Tab" || event.key === "Enter" && (event.isComposing || event.metaKey)) event.preventDefault();
              else if (event.key === "Enter" && highlighted() === null) chooseWhenFound = search().state === "asking";
            }} ref={element => { input = element; }} />
          <CommandList class="app-combobox-list" aria-label={copy.search} ref={element => { list = element; }} onScroll={event => setScrolled(rowsAbove(event.currentTarget))} style={{ "--rows-below": rows().length - drawn().length }}>
            <For each={drawn()} keyed={row => row.value}>{row => <CommandItem value={row().value} data-value={row().value} label={row().label} class="app-combobox-item" tabindex={-1}>
              <SearchRow row={row()} dismissed={rail.dismissed} recording={recording() === row().value ? refusal() ?? copy.pressAKey : null} />
            </CommandItem>}</For>
          </CommandList>
        </Command>
        <p class="switcher-footer"><span role="status">{note()}</span><Show when={canRecord()}><span class="switcher-footer-key"><KeyChip keys={SWITCHER_KEYS.record} /> {copy.footerRecord}</span></Show></p>
        <DialogFailure message={makeFailure()} dismiss={() => setMakeFailure(null)} />
        <DialogFailure message={retentionLine.message()} dismiss={() => { retentionLine.dismiss(); focusInput(); }} recover={{ run: () => { drafts.retry(); }, label: copy.retryStorage }} action={<>
          <Show when={text() !== "" && !copyFailure()}>
            <BusyButton kind="quiet" ref={focusOnRemoval(focusInput)} busyLabel={copy.copying} onClick={copyQuery}>{copied() ? copy.queryCopied : copy.copyQuery}</BusyButton>
          </Show>
          <Show when={text() !== ""}>
            <BusyButton kind="quiet" ref={focusOnRemoval(focusInput)} busyLabel={copy.discarding} onClick={discardQuery}>{copy.discardQuery}</BusyButton>
          </Show>
        </>} />
        <DialogFailure message={copyFailure() ? copy.switcherCopyFailure : null} dismiss={() => { dismissCopyFailure(); focusInput(); }} action={<>
          <BusyButton kind="quiet" ref={focusOnRemoval(focusInput)} busyLabel={copy.copying} onClick={copyQuery}>{copied() ? copy.queryCopied : copy.copyQuery}</BusyButton>
        </>} />
      </DialogContent>
    </Dialog>
  );
};
