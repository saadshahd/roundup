import { leaderKeys, CHORD_ROWS, LEADER_ROWS } from "./chords";
import { rowKey } from "../ui/RowCollection";
import { strayKey } from "./stray";
import { createMemo, createRoot, createSignal, flush, onCleanup, untrack } from "solid-js";
import { CHORDS, LEADER, chordsOf, defaultKeys, TEXT_FIELDS } from "./chords";
import type { ActionValues, Chord, LeaderKey } from "./chords";
import { matchKeybindingPress, parseKeybinding } from "tinykeys";

/** Regions follow focus; active layers precede regions. Nested layers precede their ancestors; among independent layers, the one containing focus owns shortcuts.
 * A portalled child may name its parent scope; independent surfaces need no fabricated ancestry.
 * A modal also suppresses unbound shortcuts; Escape and Tab remain the Dialog's responsibility, and plain typing in its own text field stays the field's. */
export type KeyScope =
  | { kind: "app" }
  | { kind: "leader" }
  | { kind: "region"; element: () => HTMLElement | undefined }
  | { kind: "layer"; element: () => HTMLElement | undefined; active: () => boolean; modal: boolean; parent?: KeyScope };

export type ActivationSource = "key" | "pointer";

/** Native keyboard button activation has no pointer click count. */
export const activationSource = (event: Pick<MouseEvent, "detail">): ActivationSource => event.detail === 0 ? "key" : "pointer";

type Binding = { chords: readonly string[]; when?: (event: KeyboardEvent) => boolean; run: (event: KeyboardEvent) => void };

type ActionBinding = { action: Chord | LeaderKey; chords?: readonly string[]; repeat?: true; match?: "key"; press?: string | undefined; searchable?: false; when?: Binding["when"]; capture: (focus: Element | null) => { available: () => boolean; invoke: (args?: ActionValues) => void; label?: string } };

type Registration = { scope: KeyScope; actions: ActionBinding[]; bindings: { matches: ReturnType<typeof parseKeybinding>[number][]; when: Binding["when"]; run: Binding["run"] }[] };

const registrations = new Set<Registration>();

/** Bumped as layers register and leave, so `modalOpen` read in an effect reruns. */
const [layers, setLayers] = createSignal(0, { ownedWrite: true });

const rootOf = (scope: KeyScope) => scope.kind === "app" || scope.kind === "leader" ? undefined : scope.element();

const depth = (scope: KeyScope): number => {
  if (scope.kind === "layer" && scope.parent) return depth(scope.parent) + 1;

  let element = rootOf(scope);
  let count = 0;

  while (element) { count++; element = element.parentElement ?? undefined; }

  return count;
};

const containsScope = (outer: KeyScope, inner: KeyScope): boolean => {
  if (inner.kind === "layer" && inner.parent) {
    if (inner.parent === outer || containsScope(outer, inner.parent)) return true;
  }

  const outerRoot = rootOf(outer);
  const innerRoot = rootOf(inner);

  return !!outerRoot && !!innerRoot && outerRoot !== innerRoot && outerRoot.contains(innerRoot);
};

const rank = (scope: KeyScope) => scope.kind === "layer" ? 2 : scope.kind === "region" ? 1 : 0;

/** A press with no ctrl, meta or alt inside a text field of a modal layer is the layer's own typing (a switcher's filter); it passes to the field. */
const typesInto = (event: KeyboardEvent, eligible: readonly Registration[]): boolean => {
  const target = event.target;

  return !event.ctrlKey && !event.metaKey && !event.altKey && target instanceof Element && target.matches(TEXT_FIELDS)
    && eligible.some(({ scope }) => scope.kind === "layer" && scope.modal && scope.element()?.contains(target) === true);
};

const [armed, setArmed] = createSignal(false, { ownedWrite: true });

/** The code whose key repeat is swallowed: the `⌘K` that armed the leader, or the key that ended its wait (U2239). */
let kept: string | null = null;

const MODIFIER_KEYS = new Set(["Shift", "Control", "Alt", "Meta", "CapsLock"]);

/** U2239: whether `⌘K` is waiting for its next key. */
export const leaderArmed = armed;

/** `⌘K`'s run: the leader waits for one key. */
export const armLeader = (event?: Pick<KeyboardEvent, "code">): void => {
  kept = event?.code ?? null;
  setArmed(true);
};

export const endLeader = (): void => void setArmed(false);

let questions = 0;

/** NA10: a native question is waiting for the user. Call the returned function when it is answered. */
export const questionAsked = (): (() => void) => {
  questions++;

  return () => { questions--; };
};

/** NA10: whether a native question is waiting for the user. */
export const questionPending = (): boolean => questions > 0;

/** Whether a modal layer is open (U479); the leader's wait ends when one opens. */
export const modalOpen = (): boolean => {
  layers();

  return [...registrations].some(({ scope }) => scope.kind === "layer" && scope.modal && scope.active());
};

/** The most recently mounted active modal layer, as the registrations stand now. */
const topModal = (): KeyScope | undefined => {
  layers();

  return [...registrations].filter(({ scope }) => scope.kind === "layer" && scope.modal && scope.active()).at(-1)?.scope;
};

/** `topModal` as one memo that every reader of `modalOutsideTracked` shares. */
const shownModal = createRoot(() => createMemo(topModal));

const excludes = (modal: KeyScope | undefined, owner: HTMLElement | undefined): boolean => modal?.kind === "layer" && (!owner || !modal.element()?.contains(owner));

/** Whether the most recently mounted active modal excludes this control's owner, including through a Portal. */
export const modalOutside = (owner: HTMLElement | undefined): boolean => excludes(topModal(), owner);

/** `modalOutside` for reactive readers: a registration that leaves the top modal unchanged, as when a view opens, reruns none of them. Its memo lags until Solid flushes, so code that reads once, as a click does, calls `modalOutside`. */
export const modalOutsideTracked = (owner: HTMLElement | undefined): boolean => excludes(shownModal(), owner);

/** The wait's one key: a registered leader key runs, any other key ends the wait and runs nothing. Either way the webview handles it, so no Terminal, field or Rail sees it. A lone modifier changes nothing. */
const takeLeaderKey = (event: KeyboardEvent): void => {
  if (MODIFIER_KEYS.has(event.key)) return;

  const hit = [...registrations].filter(({ scope }) => scope.kind === "leader").flatMap(({ bindings }) => bindings)
    .find((binding) => binding.matches.some((chord) => matchKeybindingPress(event, chord)) && binding.when?.(event) !== false);

  event.preventDefault();
  event.stopImmediatePropagation();
  kept = event.code;
  setArmed(false);
  hit?.run(event);
};

const eligibleAt = (focus: Element | null): Registration[] => [...registrations].filter(({ scope }) => {
    if (scope.kind === "leader") return false;

    if (scope.kind === "app") return true;

    if (scope.kind === "layer") return scope.active();

    return !!focus && !!scope.element()?.contains(focus);
  }).sort((a, b) => {
    if (a.scope.kind === "layer" && b.scope.kind === "layer") {
      if (containsScope(a.scope, b.scope)) return 1;

      if (containsScope(b.scope, a.scope)) return -1;

      const focused = (scope: KeyScope) => !!focus && !!rootOf(scope)?.contains(focus);
      const ownership = Number(focused(b.scope)) - Number(focused(a.scope));

      if (ownership) return ownership;
    }

    return rank(b.scope) - rank(a.scope) || depth(b.scope) - depth(a.scope);
  });

const dispatch = (event: KeyboardEvent): void => {
  if (!(event instanceof KeyboardEvent)) return;

  if (event.repeat && event.code === kept) {
    event.preventDefault();
    event.stopImmediatePropagation();

    return;
  }

  if (!event.repeat) kept = null;

  if (armed()) {
    takeLeaderKey(event);

    return;
  }

  const focus = document.activeElement;

  const eligible = eligibleAt(focus);

  const layer = eligible.find(({ scope }) => scope.kind === "layer");
  const modal = eligible.some(({ scope }) => scope.kind === "layer" && scope.modal);
  const region = eligible.find(({ scope }) => scope.kind === "region");

  for (const registration of eligible) {
    const { scope } = registration;

    if (scope.kind === "layer" && scope !== layer?.scope) continue;

    if (scope.kind === "region" && scope !== region?.scope) continue;

    if (modal && scope.kind !== "layer") continue;

    for (const binding of registration.bindings) {
      if (!binding.matches.some((chord) => matchKeybindingPress(event, chord)) || binding.when?.(event) === false) continue;
      event.preventDefault();
      event.stopImmediatePropagation();
      binding.run(event);

      return;
    }
  }

  if (modal && layer?.scope.kind === "layer" && event.target instanceof Node && layer.scope.element()?.contains(event.target) && rowKey(event)) return;

  strayKey(event, modal);

  if (modal && event.key !== "Escape" && event.key !== "Tab" && !typesInto(event, eligible)) event.stopImmediatePropagation();
};

/** Register within a Solid owner. Matching is tinykeys' job; guards and repeats belong to each caller.
 * The first owner installs one listener; disposing the last removes it, including across App remounts. */
export const registerKeys = (scope: KeyScope, bindings: readonly (Binding | ActionBinding)[]): void => {
  const actions = bindings.filter((binding): binding is ActionBinding => "action" in binding);

  const keys = bindings.map((binding): Binding => {
    if (!("action" in binding)) return binding;

    const { action } = binding;

    const key: Binding = {
      chords: binding.chords ?? (binding.press ? [binding.press] : "presses" in action ? untrack(() => chordsOf(action, binding.match)) : [action.press]),
      run: (event) => {
        const captured = binding.capture(event.target instanceof Element ? event.target : document.activeElement);

        if ((!event.repeat || binding.repeat) && captured.available()) {
          captured.invoke();
          flush();

          if (armed()) kept = event.code;
        }
      },
    };

    key.when = event => binding.when?.(event) !== false && (scope.kind !== "leader" || binding.capture(event.target instanceof Element ? event.target : document.activeElement).available());

    return key;
  });

  const registration: Registration = { scope, actions, bindings: keys.map(({ chords, when, run }) => ({
    matches: chords.map((chord) => parseKeybinding(chord)[0]!), when, run,
  })) };

  if (registrations.size === 0) window.addEventListener("keydown", dispatch, true);
  registrations.add(registration);
  setLayers((now) => now + 1);
  onCleanup(() => {
    registrations.delete(registration);
    setLayers((now) => now + 1);

    if (registrations.size === 0) window.removeEventListener("keydown", dispatch, true);
  });
};

/** U2572: capture the registered owners before a modal moves focus. Each invocation rechecks that same owner and target; no DOM key event is manufactured or dispatched. `all` also keeps the rows not available now (NA4). */
const captureAll = (focus: Element | null) => {
  const rows = [...CHORD_ROWS, ...LEADER_ROWS];

  const eligible = [...eligibleAt(focus), ...[...registrations].filter(({ scope }) => scope.kind === "leader")];
  const region = eligible.find(({ scope }) => scope.kind === "region")?.scope;
  const layer = eligible.find(({ scope }) => scope.kind === "layer")?.scope;

  return eligible.filter(({ scope }) => (scope.kind !== "region" || scope === region) && (scope.kind !== "layer" || scope === layer)).flatMap((registration) => registration.actions.map((binding) => {
    const captured = binding.capture(focus);
    const leader = "press" in binding.action;

    const available = () => registrations.has(registration) && captured.available();

    return {
      value: `action:${leader ? "leader" : "chord"}:${defaultKeys(binding.action)}${binding.press ? `:${binding.press}` : ""}`,
      name: binding.action.name, action: binding.action, press: binding.press, searchable: binding.searchable !== false,
      label: captured.label ?? binding.action.what,
      keys: "press" in binding.action ? leaderKeys(binding.action) : binding.action.keys,
      available,
      run: (args?: ActionValues) => { if (available()) captured.invoke(args); },
      at: rows.findIndex(row => row.name === binding.action.name && ("press" in row) === leader),
    };
  })).sort((a, b) => a.at - b.at);
};

export type CapturedAction = ReturnType<typeof captureAll>[number];

/** The actions a key could run now, once each; none under a modal. */
export const captureActions = (focus: Element | null): CapturedAction[] => {
  if (modalOpen()) return [];

  const seen = new Set<string>();

  return captureAll(focus).filter(row => {
    if (!row.available() || seen.has(row.value)) return false;
    seen.add(row.value);

    return true;
  });
};

/** NA4, NA5: every registered owner for `focus`, available or not, in the table's order. */
export const captureEvery = (focus: Element | null): CapturedAction[] => captureAll(focus);
