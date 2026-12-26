import { doorTerminalId } from "../state/doorNode";
import { closeFocused as closeBubble, bubbleElement, focusedId, focusItem as focusBubble, onBubbleFocus as trackBubbleFocus, hasTerminalFocus } from "./focus";
import { outcomeOf } from "../app/seam";
import { captureFocus, focusTarget, provideFocusTarget } from "../keys/focus";
import { createTerminalClose } from "./close";
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";
import { CHORDS, LEADER } from "../keys/chords";
import { registerKeys } from "../keys/registry";
import * as v from "valibot";
import { FlatAdd } from "../ui/FlatTab";
import { textTarget, PULL_DISTANCE } from "../ui/contextMenu";
import { Bubble } from "./Bubble";
import { idle, step } from "./pull";
import type { Pull, Pressed, Pulling } from "./pull";
import { makeEventListener } from "@solid-primitives/event-listener";
import { Tab } from "./tab";
import type { TabContext } from "./tab";
import { copy } from "./copy";
import { createBubbleFailure } from "./failures";
import { createRestartable } from "../ink/restartable";
import { createEffect, createMemo, createSignal, flush, For, onCleanup, onSettled, untrack } from "solid-js";
import { Portal } from "@solidjs/web";
import { createBubblesModel, samePlaces } from "./model";
import type { Arrival } from "./model";
import { HintLine } from "../keys/HintLine";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { Icon } from "../ink/Icon";
import { Tip } from "../ui/Tip";
import { surfaceOpen } from "../ui/openSurfaces";
import { isWorkstream, resolvedWorkstream, siblingsOf } from "../state/railTopology";
import { useConnectedProject, useCreation } from "../state/connectedProject";
import type { Screens } from "../terminal/screens";
import {
  arrived, clamped, clearances, defaultPlace, extentOf, placesStorage, reconciledPlaces, REVEAL_BUBBLE, shownFor, shownName,
} from "./places";
import type { Place, Extent } from "./places";
import { renumbered } from "../state/renumber";
import { askOnce } from "../settings/warnings";
import "./styles.css";

const ESCAPE = "Escape".split(" ");

const KEY_SEPARATOR = "\u0001";

const idOfKey = (key: string): string => key.split(KEY_SEPARATOR)[0]!;

const schema = v.strictObject({ name: v.string(), base: v.string() });

const syncStackAttributes = (stack: HTMLElement, rooted: boolean, open: boolean): (() => void) => {
  stack.toggleAttribute("data-root-terminal", rooted);
  stack.toggleAttribute("data-bubble-open", open);

  return () => {
    stack.removeAttribute("data-root-terminal");
    stack.removeAttribute("data-bubble-open");
  };
};

export const Bubbles = (props: {
  screens: Screens;
}) => {
  const connected = useConnectedProject();
  const { rail, app } = connected;
  const path = connected.project.path;
  const store = placesStorage(path);
  const drafts = connected.drafts;
  drafts.validate("bubbles", schema);
  drafts.registerRecovery("bubbles", (draft, facts) => {
    return facts.daemonExit() !== null ? "unavailable" : facts.rail.failure() ? "unverified"
      : facts.rail.terminals().some(terminal => terminal.incarnation === draft.destination.object && terminal.id === draft.destination.recipient && terminal.running) ? "available" : "unavailable";
  });
  const records = createMemo(() => drafts.list().filter(draft => draft.destination.surface === "bubbles"));
  const recoveryLine = dismissable(() => (problem() ? (copy.draftRetention(connected.project.name, copy.terminalName, problem()!.cause)) : null) || null);

  const problem = () => {
    const failure = drafts.problem();

    return failure?.destination && failure.destination.surface !== "bubbles" ? null : failure;
  };

  createMessageToast({ started: true,
    get message() { return recoveryLine.message(); },
    dismiss: recoveryLine.dismiss,
    get recover() { return problem() ? { run: () => drafts.retry(), label: copy.storageRetry } : undefined; },
  });


  const model = createBubblesModel(store, () => connected.daemonExit() === null, rail);
  const { places, commitPlaces, wanted, setWanted, reserved } = model;

  const refreshPlaces = (event: StorageEvent) => {
    if (event.storageArea === window.sessionStorage && event.key === `roundup:bubble-places:${path}`) model.reload();
  };

  makeEventListener(window, "storage", refreshPlaces);

  const failures = createBubbleFailure(() => connected.daemonExit() !== null ? "unknown" : rail.terminals());
  const { failure, set: setFailure } = failures;

  const clearItemFailure = (terminal: { id: string; incarnation: string }) => {
    rail.commandFailure.acknowledgeTerminal(terminal);
    failures.clearTerminal(terminal);
  };

  const bubbleMenus = new Map<string, (event: MouseEvent) => void>();
  const opening = () => model.opening().kind === "opening";

  const abortOpening = (reason?: DOMException): void => {
    const current = untrack(model.opening);

    if (current.kind === "opening") untrack(() => current.controller.abort(reason));
  };

  onCleanup(() => abortOpening());
  createEffect(rail.selected, () => { abortOpening(); }, { defer: true });
  const [layer, setLayer] = createSignal<HTMLElement>();
  const [stack, setStack] = createSignal<HTMLElement>();
  const [bar, setBar] = createSignal<HTMLElement>();
  let newTerminal: HTMLElement | undefined;
  provideFocusTarget("terminal.new", () => newTerminal);
  const parkedTabs = document.createElement("div");
  const [measured, setMeasured] = createSignal(false);
  const [origin, setOrigin] = createSignal({ left: 0, top: 0, width: 0, height: 0 });
  const [editing, setEditing] = createRestartable<{ id: string } | null>(rail.selected, null);
  onSettled(() => {
    const parent = layer()?.parentElement ?? undefined;

    setStack(parent);
    setBar(parent?.querySelector<HTMLElement>(".resource-agent") ?? undefined);
  });
  let before: Element | null = null;

  const extent = (): Extent => extentOf(layer());

  const [fromRoot, setFromRoot] = createSignal<readonly { id: string; listed: boolean }[]>([]);
  const [openedHere, setOpenedHere] = createRestartable<readonly string[]>(rail.selected, []);

  const shown = createMemo(() => {
    if (rail.selected() === null) return rail.terminals().filter((terminal) => terminal.owner === path || fromRoot().some(root => root.id === terminal.id));
    const eligible = shownFor(rail.terminals(), rail.nodes, rail.selected());

    return [...eligible, ...rail.terminals().filter(terminal => openedHere().includes(terminal.id) && !eligible.some(shown => shown.id === terminal.id))];
  });

  const placeOf = (id: string): Place => places()[id] ?? defaultPlace(extent());

  let lastSelected: string | null | undefined;

  createEffect(
    () => {
      if (!measured()) return null;

      const eligible = shown();
      const chosen = rail.selected();
      const folds = lastSelected !== undefined && chosen !== lastSelected && rail.nodes.some((candidate) => candidate.id === chosen && candidate.kind === "agent");

      return { eligible, chosen, folds, current: model.opening() };
    },
    plan => {
      if (plan === null) return;

      const { eligible, chosen, folds, current } = plan;

      lastSelected = chosen;

      const prior = untrack(places);
      const next = reconciledPlaces(prior, eligible, { folds, selecting: current.kind === "opening" && chosen === current.selection, fresh: () => defaultPlace(untrack(extent)) });

      if (!samePlaces(next, prior)) commitPlaces(next);
    },
  );

  const setPlace = (id: string, place: Place): void => {
    commitPlaces({ ...places(), [id]: place });
  };

  const nameFor = (terminal: TerminalInfo): string => shownName(terminal, places()[terminal.id]);

  const rename = (terminal: TerminalInfo, value: string): string | null => {
    const name = value.trim();

    if (name === nameFor(terminal) || (name === "" && places()[terminal.id]?.name === undefined)) return null;

    const { name: _previous, ...place } = placeOf(terminal.id);

    return model.commitRename({ ...places(), [terminal.id]: name === "" ? place : { ...place, name } });
  };

  const show = (id: string | null) => {
    if (id !== null && !shown().some((terminal) => terminal.id === id)) return places();

    const next = { ...places() };

    for (const terminal of shown()) next[terminal.id] = { ...placeOf(terminal.id), min: terminal.id !== id };
    commitPlaces(next);

    return next;
  };

  createEffect(
    () => connected.daemonExit() !== null ? null : new Set(rail.terminals().map((terminal) => terminal.id)),
    listed => {
      if (listed === null) {
        store.clear();

        return;
      }

      const roots = untrack(fromRoot);

      const retained = roots.filter(root => !root.listed || listed.has(root.id))
        .map(root => !root.listed && listed.has(root.id) ? { ...root, listed: true } : root);

      if (retained.length !== roots.length || retained.some((root, index) => root !== roots[index])) setFromRoot(retained);
      const prior = untrack(places);
      const kept = Object.fromEntries(Object.entries(prior).filter(([id]) => listed.has(id)));

      if (Object.keys(kept).length !== Object.keys(prior).length) commitPlaces(kept);
    },
  );

  createEffect(layer, host => {
    if (!host || typeof ResizeObserver === "undefined") return;

    const watched = new ResizeObserver(() => sync());
    let edges: Element[] = [];

    const sync = (): void => {
      const parent = host.parentElement;
      setBar(parent?.querySelector<HTMLElement>(".resource-agent") ?? undefined);
      const stack = parent?.getBoundingClientRect();
      const { boxes, watched: nextEdges } = clearances(parent);

      for (const edge of edges) if (!nextEdges.includes(edge)) watched.unobserve(edge);

      for (const edge of nextEdges) if (!edges.includes(edge)) watched.observe(edge);
      edges = nextEdges;
      const tops = boxes().map(box => box.top);
      host.style.bottom = stack ? `${Math.max(0, stack.bottom - Math.min(stack.bottom, ...tops))}px` : "";

      const corner = host.getBoundingClientRect();
      setOrigin((prior) => (prior.left === corner.left && prior.top === corner.top && prior.width === corner.width && prior.height === corner.height ? prior : { left: corner.left, top: corner.top, width: corner.width, height: corner.height }));

      if (corner.width <= 0 || corner.height <= 0) return;
      const prior = untrack(places);
      const next = Object.fromEntries(Object.entries(prior).map(([id, place]) => [id, clamped(place, untrack(extent))]));

      if (!samePlaces(next, prior)) commitPlaces(next);

      setMeasured(true);
    };

    watched.observe(host);
    window.addEventListener("resize", sync);

    if (host.parentElement) watched.observe(host.parentElement);

    const arrivals = new MutationObserver((records) => {
      if (records.some((record) => !host.contains(record.target)) && arrived(host.parentElement, untrack(bar), edges)) sync();
    });

    if (host.parentElement) arrivals.observe(host.parentElement, { childList: true, subtree: true });
    sync();

    return () => {
      window.removeEventListener("resize", sync);
      watched.disconnect();
      arrivals.disconnect();
    };
  });

  const readOnly = () => connected.daemonExit() !== null;

  const { close, closing, toastFailure, reportFailure, mounted } = createTerminalClose(connected, shown, nameFor, (message, terminal) => setFailure(message === null ? null : { message, terminal: terminal ?? null }), clearItemFailure, failure);
  toastFailure({ message: () => failure()?.message ?? null, dismiss: () => setFailure(null), again: () => failure()?.terminal === null ? async () => { setFailure(null); await open(); } : undefined });

  const focusItem = (id: string, place = places()[id]) => focusBubble(id, place, props.screens);

  let generation = 0;

  const toggleMinimised = (id: string, wasMin = placeOf(id).min): void => {
    const focus = captureFocus(true);
    const place = { ...placeOf(id), min: wasMin };

    if (place.min) { show(id); flush(); }
    else setPlace(id, { ...place, min: true });
    const revision = generation;

    queueMicrotask(() => { if (generation === revision) focus(() => focusItem(id)); });
  };

  const closeFocused = (focus: Element | null): void => closeBubble(focus, before, async id => {
    await close(id);

    return failure() === null && !shown().some(terminal => terminal.id === id);
  });

  const terminalOwner = () => resolvedWorkstream(rail.nodes, rail.selected()) ?? siblingsOf(rail.nodes, null).find(isWorkstream)?.id ?? null;

  const openTerminal = async (current = () => true, focus = true, home = terminalOwner()): Promise<string | null> => {
    const workstream = home;
    const selection = rail.selected();

    if (opening() || readOnly()) return null;
    const opener = document.activeElement;
    let focusReturn = captureFocus(true);
    const destination = Promise.withResolvers<Arrival>();
    const begun = model.open(selection, destination.resolve);

    if (begun === null) return null;
    const { key, controller } = begun;
    let prepared: Awaited<ReturnType<Screens["prepare"]>> | undefined;

    const cancelled = () => {
      const host = bubbleElement(key);
      const restore = focus && rail.selected() === selection && host?.contains(document.activeElement);
      setPlace(key, { ...placeOf(key), min: true });

      if (restore) captureFocus(true)(() => {
        if (opener instanceof HTMLElement && opener.isConnected && opener !== document.body) opener.focus();
        else focusTarget("terminal.new")?.focus({ preventScroll: true });
      });
    };

    controller.signal.addEventListener("abort", cancelled, { once: true });

    try {
      const target = mounted() ? await destination.promise : null;

      if (focus && target && focusReturn(() => target.host.closest(".bubble")?.querySelector<HTMLElement>(".bubble-controls button")?.focus({ preventScroll: true }))) focusReturn = captureFocus();
      prepared = target ? await props.screens.prepare(target.host, target.settled, controller.signal) : undefined;

      if ((focus && !current()) || rail.selected() !== selection) return null;
      const opened = await app.rpc("terminal.open", { workstream, ...prepared?.size });

      if (controller.signal.aborted && controller.signal.reason?.message === copy.terminalPreparationCancelled) {
        await app.rpc("terminal.close", { id: opened.terminal_id });
        await rail.refresh({ terminals: true });

        return null;
      }

      prepared?.bind(opened.terminal_id);
      const place = placeOf(key);
      const placed = { ...places(), [opened.terminal_id]: place };

      commitPlaces(placed);
      const available = () => mounted() && !controller.signal.aborted && current() && rail.selected() === selection;

      if (available()) {
        setFromRoot(prior => selection === null ? [...prior, { id: opened.terminal_id, listed: rail.terminals().some(terminal => terminal.id === opened.terminal_id) }] : []);

        if (selection !== null && (workstream === null || resolvedWorkstream(rail.nodes, selection) !== workstream)) setOpenedHere(prior => [...prior, opened.terminal_id]);
      } else commitPlaces({ ...placed, [opened.terminal_id]: { ...place, min: true } });
      failures.clearGeneral();
      rail.commandFailure.acknowledge(null);
      await rail.refresh({ terminals: true });
      model.reserve(key, opened.terminal_id);

      if (available() && focus) setWanted({ id: opened.terminal_id, focus: focusReturn });

      if (available()) {
        if (!focus) show(opened.terminal_id);
      } else {
        setWanted(prior => prior?.id === opened.terminal_id ? null : prior);
        setPlace(opened.terminal_id, { ...placeOf(opened.terminal_id), min: true });
      }

      return opened.terminal_id;
    } catch (thrown) {
      if (!(thrown instanceof Error)) throw thrown;

      if (prepared || !controller.signal.aborted) reportFailure(thrown, copy.newTerminal, undefined, () => {
        if (workstream !== null && !rail.nodes.some(node => node.id === workstream && node.kind === "workstream")) {
          rail.commandFailure.show(copy.terminalOriginalWorkstreamUnavailable);

          return;
        }

        if (outcomeOf(thrown) === "failed") void openTerminal(() => false, false, workstream);
        else void askOnce(app, "new-terminal-again", { title: copy.newTerminal, message: copy.terminalOpenAgainQuestion, okLabel: copy.newTerminal, cancelLabel: copy.keep }).then(accepted => { if (accepted) void openTerminal(() => false, false, workstream); });
      });

      return null;
    } finally {
      controller.signal.removeEventListener("abort", cancelled);
      controller.abort();
      prepared?.dispose();
      model.finish(key);

      if (mounted() && focus && failure() !== null && shown().length === 0) focusReturn(() => focusTarget("terminal.new")?.focus({ preventScroll: true }));
    }
  };

  useCreation("terminal", home => {
    void openTerminal(() => true, true, home);
  });

  const open = async (): Promise<void> => {
    await openTerminal();
  };

  let lastFocused: string | null = null;

  const [leaving, setLeaving] = createSignal<{ focus: ReturnType<typeof captureFocus>; id: string | null; tab: boolean } | null>(null);

  const unsubscribeRenumber = rail.onRenumber(moves => {
    const active = document.activeElement;
    const focusedHere = focusedId(active);
    const order = untrack(shown).map(terminal => terminal.id);

    if (focusedHere !== null && active?.isConnected) {
      const now = renumbered(moves, focusedHere);
      const after = order.slice(order.indexOf(focusedHere) + 1).map(id => renumbered(moves, id)).find(id => id !== null);
      const before = order.slice(0, order.indexOf(focusedHere)).map(id => renumbered(moves, id)).findLast(id => id !== null);

      setLeaving({ focus: captureFocus(true), id: now ?? after ?? before ?? null, tab: now === null });
    }

    model.renumber(moves);
    setFromRoot(prior => prior.flatMap(root => {
      const id = renumbered(moves, root.id);

      return id === null ? [] : [{ ...root, id }];
    }));
    setOpenedHere(prior => prior.flatMap(id => renumbered(moves, id) ?? []));

    if (lastFocused !== null) lastFocused = renumbered(moves, lastFocused);
    setWanted(prior => {
      const id = prior === null ? null : renumbered(moves, prior.id);

      return prior === null || id === null ? null : { ...prior, id };
    });
    setEditing(prior => prior !== null && moves.has(prior.id) ? null : prior);
  });

  onCleanup(unsubscribeRenumber);

  const lastTarget = (): string | null => {
    const ids = shown().filter((terminal) => !closing().has(terminal.id)).map((terminal) => terminal.id);

    return lastFocused !== null && ids.includes(lastFocused) ? lastFocused : (ids.at(-1) ?? null);
  };

  const holdAt = (id: string, pointer: { x: number; y: number }): void => {
    const box = layer()?.getBoundingClientRect();
    const header = bubbleElement(id)?.querySelector<HTMLElement>(".bubble-header")?.offsetHeight ?? 0;
    const place = placeOf(id);
    const placed = show(id);

    commitPlaces({ ...placed, [id]: clamped({ ...place, min: false, x: pointer.x - (box?.left ?? 0) - place.w / 2, y: pointer.y - (box?.top ?? 0) - header / 2 }, extent()) });
  };

  const pulling = () => {
    let pull: Pull = idle();
    let disposed = false;

    const apply = (running: Pulling): void => {
      running.frame = null;

      if (running.id !== null) holdAt(running.id, running.pointer);
    };

    const schedule = (running: Pulling): void => {
      running.frame ??= requestAnimationFrame(() => apply(running));
    };

    const leave = (event: "release" | "cancel"): Pulling | null => {
      const was = pull;

      if (was.kind === "idle") return null;
      pull = step(was, { type: event });

      if (was.kind !== "pulling") return null;

      if (was.frame !== null) {
        cancelAnimationFrame(was.frame);
        apply(was);
      }

      return was;
    };

    const cancel = (): void => {
      if (pull.kind === "idle") return;
      generation += 1;
      leave("cancel");
    };

    onCleanup(() => { disposed = true; cancel(); });
    createEffect(() => rail.selected(), () => { generation += 1; cancel(); }, { defer: true });

    const blocked = (): boolean =>
      resolvedWorkstream(rail.nodes, rail.selected()) === null || opening() || readOnly() || surfaceOpen();

    const start = (pressed: Pressed): void => {
      const running = step(pressed, { type: "start" });

      pull = running;

      if (running.kind !== "pulling") return;

      const target = lastTarget();

      if (target !== null) {
        running.id = target;
        holdAt(target, running.pointer);

        return;
      }

      const request = generation;
      const selected = running.selection;
      const current = () => !disposed && generation === request && rail.selected() === selected;

      void openTerminal(current, false).then((opened) => {
        if (opened === null || !current()) return;

        running.id = opened;
        holdAt(opened, running.pointer);

        if (pull === running) running.openedId = opened;
        else focusItem(opened);
      });
    };

    const down = (event: PointerEvent): void => {
      cancel();
      generation += 1;
      pull = step(pull, { type: "clear" });

      if (event.pointerType !== "mouse" || event.button !== 2 || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey || textTarget(event.target) || blocked()) return;

      pull = step(pull, { type: "press", press: { x: event.clientX, y: event.clientY }, selection: rail.selected(), target: event.target, pointerId: event.pointerId });
    };

    const mine = (event: PointerEvent): boolean =>
      pull.kind !== "idle" && (event.pointerId === undefined || event.pointerId === pull.pointerId);

    const move = (event: PointerEvent): void => {
      if (pull.kind === "idle" || !mine(event)) return;

      pull.pointer = { x: event.clientX, y: event.clientY };

      if (pull.kind === "pressed") {
        if ((event.buttons & 2) === 0 || Math.hypot(pull.pointer.x - pull.press.x, pull.pointer.y - pull.press.y) < PULL_DISTANCE) return;

        start(pull);
      }

      event.stopPropagation();

      if (pull.kind === "pulling" && pull.id !== null) schedule(pull);
    };

    const up = (event: PointerEvent): void => {
      if (!mine(event)) return;

      if (pull.kind === "pulling") event.stopPropagation();

      const was = leave("release");

      if (was?.openedId != null) focusItem(was.openedId);
    };

    const swallow = (event: Event): void => {
      if (pull.kind === "pulling") event.stopPropagation();
    };

    const swallowRelease = (event: Event): void => {
      if (pull.kind !== "pulling" && !(pull.kind === "idle" && pull.swallowUp)) return;

      pull = step(pull, { type: "mouseup" });
      event.stopPropagation();
    };

    const menu = (event: Event): void => {
      if (pull.kind !== "pulling" && !(pull.kind === "idle" && pull.swallowMenu)) return;

      pull = step(pull, { type: "menu" });
      event.preventDefault();
      event.stopPropagation();
    };

    makeEventListener(window, "pointerdown", down, true);
    makeEventListener(window, "pointermove", move, true);
    makeEventListener(window, "pointerup", up, true);
    makeEventListener(window, "pointercancel", event => { if (event.pointerId === undefined || mine(event)) cancel(); }, true);
    makeEventListener(window, "blur", event => { if (event.target === event.currentTarget) cancel(); }, true);
    makeEventListener(window, "focusin", event => { if (pull.kind !== "idle" && event.target !== pull.target) cancel(); }, true);
    makeEventListener(window, "mousemove", swallow, true);
    makeEventListener(window, "mouseup", swallowRelease, true);
    makeEventListener(window, "contextmenu", menu, true);
    registerKeys({ kind: "app" }, [{
      chords: ESCAPE,
      when: () => pull.kind === "pulling",
      run: cancel,
    }]);
  };

  pulling();

  createEffect(
    createMemo(() => {
      const request = wanted();

      return request !== null && shown().some((terminal) => terminal.id === request.id) ? request : null;
    }),
    request => {
      if (request === null) return;
      const { id, focus } = request;

      queueMicrotask(() => {
        if (wanted() !== request || bubbleElement(id) === null) return;

        if (!focus(() => { const placed = show(id); flush(); focusItem(id, placed[id]); })) setPlace(id, { ...placeOf(id), min: true });

        if (wanted() === request) setWanted(null);
      });
    },
  );

  createEffect(
    createMemo(() => {
      const target = leaving();

      return target !== null && (target.id === null || shown().some(terminal => terminal.id === target.id)) ? target : null;
    }),
    target => {
      if (target === null) return;

      queueMicrotask(() => {
        if (leaving() !== target) return;

        setLeaving(null);
        target.focus(() => untrack(() => {
          if (target.id === null) focusTarget("terminal.new")?.focus();
          else if (target.tab) focusTarget(`bubble.${target.id}.tab`)?.focus();
          else focusItem(target.id);
        }));
      });
    },
  );

  const outsideEditor = (focus: EventTarget | null): boolean => !(focus instanceof Element && focus.closest(".terminal-tab-editor"));

  registerKeys({ kind: "app" }, [
    { action: CHORDS["terminal.new"],
      when: (press) => outsideEditor(press.target),
      capture: (focus) => {
        const owner = terminalOwner();

        return {
          available: () => outsideEditor(focus) && !opening() && !readOnly() && terminalOwner() === owner,
          invoke: () => void open(),
        };
      },
    },
  ]);

  const mainTerminal = (): string | null => {
    const id = doorTerminalId(rail.nodes.find((node) => node.id === rail.selected()));

    return id !== null && focusTarget("pane.terminal") ? id : null;
  };

  const switchPair = (focus: Element | null) => {
    const selected = rail.selected();
    const main = mainTerminal();
    const fromBubble = focusedId(focus);
    const target = fromBubble ?? lastTarget();
    const inTerminal = hasTerminalFocus(focus);
    const toAgent = fromBubble !== null && focus?.closest(".bubble") !== null;

    return {
      available: () => focus?.isConnected === true && inTerminal && !readOnly() && main !== null && mainTerminal() === main
        && rail.selected() === selected && target !== null && shown().some((terminal) => terminal.id === target) && !closing().has(target),
      invoke: () => {
        if (toAgent) {
          show(null);
          props.screens.emulatorFor(main!).focus();
        } else {
          const permission = captureFocus(true);
          show(target);
          queueMicrotask(() => permission(() => {
            if (focus?.isConnected && !readOnly() && rail.selected() === selected && mainTerminal() === main && shown().some((terminal) => terminal.id === target) && !closing().has(target!) && !placeOf(target!).min) props.screens.emulatorFor(target!).focus();
          }));
        }
      },
    };
  };

  registerKeys({ kind: "app" }, [{
    action: CHORDS["terminal.switch"],
    when: (press) => hasTerminalFocus(press.target instanceof Element ? press.target : null),
    capture: switchPair,
  }]);

  const hasFocusedBubble = (focus: Element | null): boolean => {
    const id = focusedId(focus);

    return focus?.isConnected === true && id !== null && shown().some((terminal) => terminal.id === id) && !readOnly() && !closing().has(id);
  };

  registerKeys({ kind: "leader" }, [
    { action: LEADER["leader.bubble-minimise"], capture: (focus) => {
      const id = focusedId(focus);
      const wasMin = id !== null && placeOf(id).min;

      return { available: () => hasFocusedBubble(focus), invoke: () => toggleMinimised(id!, wasMin) };
    } },
    { action: LEADER["leader.bubble-close"], capture: (focus) => ({ available: () => hasFocusedBubble(focus), invoke: () => closeFocused(focus) }) },
  ]);

  const onFocusIn = (event: FocusEvent): void => {
    if (!(event.target instanceof Element) || event.target.closest("[data-bubble]")) return;

    before = event.target;
  };

  const onBubbleFocus = (event: FocusEvent): void => trackBubbleFocus(event, id => { lastFocused = id; });

  const onFocusLeave = (event: FocusEvent): void => {
    const { target } = event;

    if (!(target instanceof Element) || target.closest("[data-bubble], .bubble-frame, .terminal-tab-pair, [role=menu], [role=menuitem]")) return;

    const unfolded = shown().filter(({ id }) => !placeOf(id).min);

    if (unfolded.length > 0) commitPlaces({ ...places(), ...Object.fromEntries(unfolded.map(({ id }) => [id, { ...placeOf(id), min: true }])) });
  };

  const onReveal = (event: Event): void => {
    const id = event instanceof CustomEvent ? String(event.detail) : null;

    if (id === null || !shown().some((terminal) => terminal.id === id)) return;

    const focus = captureFocus(true);
    show(id); flush();
    queueMicrotask(() => focus(() => focusItem(id)));
  };

  makeEventListener(window, REVEAL_BUBBLE, onReveal);
  makeEventListener(document, "focusin", onFocusIn);
  makeEventListener(document, "focusin", onBubbleFocus);
  makeEventListener(document, "focusin", onFocusLeave);

  const shownIds = createMemo(() => shown().map((terminal) => terminal.id), { equals: (a, b) => a.length === b.length && a.every((id, at) => id === b[at]) });

  const tabKeys = createMemo(() => shown().map(terminal => `${terminal.id}${KEY_SEPARATOR}${terminal.incarnation}`), { equals: (a, b) => a.length === b.length && a.every((key, at) => key === b[at]) });

  const bubbleKeys = createMemo(() => {
    const { preparing, keyOf } = model.reservations();

    return [...preparing, ...shown().map(terminal => keyOf.get(terminal.id) ?? `${terminal.id}${KEY_SEPARATOR}${terminal.incarnation}`)];
  });

  createEffect(() => ({
    host: stack() ?? layer()?.parentElement ?? undefined,
    rooted: rail.selected() === null && shown().length > 0,
    open: bubbleKeys().some(key => !placeOf(reserved()[key] ?? idOfKey(key)).min),
  }),
  target => target.host ? syncStackAttributes(target.host, target.rooted, target.open) : undefined);

  const tabContext: TabContext = {
    props, connected, schema, drafts, records, editing, setEditing, shown, nameFor, placeOf, toggleMinimised, readOnly, rename,
    setFailure, clearItemFailure, lastTarget, close, bubbleMenus,
  };

  return <div class="bubbles" ref={setLayer}>
      <For each={bubbleKeys()}>{key => {
        const id = () => reserved()[key] ?? idOfKey(key);

        return <Bubble id={id()} preparing={reserved()[key] === null} hostRef={(host, settled) => model.arrive(key, { host, settled })} screens={props.screens} name={shown().find(terminal => terminal.id === id()) ? nameFor(shown().find(terminal => terminal.id === id())!) : ""} place={placeOf(id())} placed={places()[id()] !== undefined} origin={origin()} extent={extent} setPlace={setPlace} readOnly={readOnly} close={terminal => reserved()[key] === null ? Promise.resolve(abortOpening(new DOMException(copy.terminalPreparationCancelled))) : close(terminal)} menu={event => bubbleMenus.get(id())?.(event)} toggleMinimised={terminal => { if (reserved()[key] === null) abortOpening(); else toggleMinimised(terminal); }} />;
      }}</For>
      <Portal mount={bar() ?? parkedTabs}>
        <div class="terminal-tabs-host" data-flat-bar="">
          <div class="terminal-tabs" role="group" aria-label={copy.terminals} onFocusIn={(event) => {
            if (event.target instanceof HTMLElement) event.target.scrollIntoView({ block: "nearest", inline: "nearest" });
          }}>
            <div class="terminal-tab-list"><For each={tabKeys()}>{key => <Tab id={idOfKey(key)} ctx={tabContext} />}</For></div>
            <div class="terminal-tabs-actions">
              <Tip kind="fixed" name={copy.newTerminal} text={copy.newTerminal}>{trigger => <FlatAdd {...trigger({ ref: element => { newTerminal = element; }, onClick: () => void open() })} data-button="add" class="terminal-new" aria-label={copy.newTerminal}><Icon name="plus" /></FlatAdd>}</Tip>
            </div>
          </div>
          <HintLine />
        </div>
      </Portal>
    </div>;
};
