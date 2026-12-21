import { leaderKeys, CHORD_ROWS, LEADER_ROWS } from "./chords";
import { rowKey } from "../ui/RowCollection";
import { strayKey } from "./stray";
import { copy } from "./copy";
import { createSignal, flush, onCleanup, untrack } from "solid-js";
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

const registrations: Registration[] = [];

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
const typesInto = (event: KeyboardEvent): boolean => {
  const target = event.target;

  return !event.ctrlKey && !event.metaKey && !event.altKey && target instanceof Element && target.matches(TEXT_FIELDS)
    && registrations.some(({ scope }) => scope.kind === "layer" && scope.modal && scope.active() && scope.element()?.contains(target) === true);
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

  return registrations.some(({ scope }) => scope.kind === "layer" && scope.modal && scope.active());
};

/** The most recently mounted active modal layer, as the registrations stand now. */
const topModal = (): KeyScope | undefined => {
  layers();

  return registrations.findLast(({ scope }) => scope.kind === "layer" && scope.modal && scope.active())?.scope;
};

const excludes = (modal: KeyScope | undefined, owner: HTMLElement | undefined): boolean => modal?.kind === "layer" && (!owner || !modal.element()?.contains(owner));

/** Whether the most recently mounted active modal excludes this control's owner, including through a Portal. */
export const modalOutside = (owner: HTMLElement | undefined): boolean => excludes(topModal(), owner);

/** `modalOutside` for reactive readers: it reads the top modal directly and tracks the registrations. */
export const modalOutsideTracked = (owner: HTMLElement | undefined): boolean => excludes(topModal(), owner);

/** The wait's one key: a registered leader key runs, any other key ends the wait and runs nothing. Either way the webview handles it, so no Terminal, field or Rail sees it. A lone modifier changes nothing. */
const takeLeaderKey = (event: KeyboardEvent): void => {
  if (MODIFIER_KEYS.has(event.key)) return;

  let hit: Registration["bindings"][number] | undefined;

  for (const { scope, bindings } of registrations) {
    if (scope.kind !== "leader") continue;

    hit = bindings.find((binding) => binding.matches.some((chord) => matchKeybindingPress(event, chord)) && binding.when?.(event) !== false);

    if (hit) break;
  }

  event.preventDefault();
  event.stopImmediatePropagation();
  kept = event.code;
  setArmed(false);
  hit?.run(event);
};

const isEligible = ({ scope }: Registration, focus: Element | null): boolean => {
  if (scope.kind === "leader") return false;

  if (scope.kind === "app") return true;

  if (scope.kind === "layer") return scope.active();

  return !!focus && !!scope.element()?.contains(focus);
};

const order = (focus: Element | null) => (a: Registration, b: Registration): number => {
  if (a.scope.kind === "layer" && b.scope.kind === "layer") {
    if (containsScope(a.scope, b.scope)) return 1;

    if (containsScope(b.scope, a.scope)) return -1;

    const focused = (scope: KeyScope) => !!focus && !!rootOf(scope)?.contains(focus);
    const ownership = Number(focused(b.scope)) - Number(focused(a.scope));

    if (ownership) return ownership;
  }

  return rank(b.scope) - rank(a.scope) || depth(b.scope) - depth(a.scope);
};

const eligibleAt = (focus: Element | null): Registration[] => registrations.filter((registration) => isEligible(registration, focus)).sort(order(focus));

const bestOf = (kind: "layer" | "region", focus: Element | null): Registration | undefined => {
  const before = order(focus);
  let best: Registration | undefined;

  for (const registration of registrations) {
    if (registration.scope.kind !== kind || !isEligible(registration, focus)) continue;

    if (!best || before(registration, best) < 0) best = registration;
  }

  return best;
};

const runFirst = (registration: Registration, event: KeyboardEvent): boolean => {
  for (const binding of registration.bindings) {
    if (!binding.matches.some((chord) => matchKeybindingPress(event, chord)) || binding.when?.(event) === false) continue;
    event.preventDefault();
    event.stopImmediatePropagation();
    binding.run(event);

    return true;
  }

  return false;
};

const runIn = (match: (scope: KeyScope) => boolean, event: KeyboardEvent): boolean => registrations.some((registration) => match(registration.scope) && runFirst(registration, event));

const runChosen = (chosen: Registration | undefined, event: KeyboardEvent): boolean => !!chosen && runIn((scope) => scope === chosen.scope, event);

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

  const layer = bestOf("layer", focus);
  const modal = registrations.some(({ scope }) => scope.kind === "layer" && scope.modal && scope.active());
  const region = modal ? undefined : bestOf("region", focus);

  if (runChosen(layer, event) || runChosen(region, event)) return;

  if (!modal && runIn((scope) => scope.kind === "app", event)) return;

  if (modal && layer?.scope.kind === "layer" && event.target instanceof Node && layer.scope.element()?.contains(event.target) && rowKey(event)) return;

  strayKey(event, modal);

  if (modal && event.key !== "Escape" && event.key !== "Tab" && !typesInto(event)) event.stopImmediatePropagation();
};

export const liveOwnerConflicts = (): string[] => {
  const seen = new Set<string>();
  const twice = new Set<string>();

  for (const { scope, actions } of registrations) {
    if (scope.kind !== "app" && scope.kind !== "leader") continue;

    for (const { action, press } of actions) {
      const key = `${scope.kind}:${action.name}:${press ?? ""}`;

      if (seen.has(key)) twice.add(key);
      seen.add(key);
    }
  }

  return [...twice];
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

  // listener-owner: one capture listener for all registrations, removed when the last leaves
  if (registrations.length === 0) window.addEventListener("keydown", dispatch, true);
  const at = registrations.findIndex((other) => rank(other.scope) < rank(scope));

  registrations.splice(at < 0 ? registrations.length : at, 0, registration);
  setLayers((now) => now + 1);

  if (import.meta.env.DEV && scope.kind !== "region" && scope.kind !== "layer") setTimeout(() => {
    const conflicts = liveOwnerConflicts();

    if (conflicts.length > 0) throw new Error(copy.secondLiveOwner(conflicts.join(", ")));
  });

  onCleanup(() => {
    const index = registrations.indexOf(registration);

    if (index >= 0) registrations.splice(index, 1);
    setLayers((now) => now + 1);

    // listener-owner: pairs the add above
    if (registrations.length === 0) window.removeEventListener("keydown", dispatch, true);
  });
};

export type ReservedChord = { key: string; shift: boolean; control: boolean; option: boolean; command: boolean };

const PRINTED_KEY = /^(?:Key([A-Z])|Digit([0-9]))$/;

const reservedChordOf = ([required, , code]: Registration["bindings"][number]["matches"][number]): ReservedChord | undefined => {
  const down = new Set(required.map((name) => name.toLowerCase()));
  const printed = PRINTED_KEY.exec(`${code}`);
  const key = printed?.[1]?.toLowerCase() ?? printed?.[2];
  const control = down.has("control") || down.has("ctrl");
  const option = down.has("alt");

  return key === undefined || down.has("meta") || down.has("$mod") || !(control || option) ? undefined : { key, shift: down.has("shift"), control, option, command: false };
};

export const appChordsWithoutCommand = (): ReservedChord[] => {
  layers();

  const chords = registrations.filter(({ scope }) => scope.kind === "app").flatMap(({ bindings }) => bindings.flatMap(({ matches }) => matches.map(reservedChordOf)));

  return [...new Map(chords.flatMap((chord) => chord ? [[JSON.stringify(chord), chord] as const] : [])).values()];
};

/** U2572: capture the registered owners before a modal moves focus. Each invocation rechecks that same owner and target; no DOM key event is manufactured or dispatched. `all` also keeps the rows not available now (NA4). */
const captureAll = (focus: Element | null) => {
  const rows = [...CHORD_ROWS, ...LEADER_ROWS];

  const eligible = [...eligibleAt(focus), ...registrations.filter(({ scope }) => scope.kind === "leader")];
  const region = eligible.find(({ scope }) => scope.kind === "region")?.scope;
  const layer = eligible.find(({ scope }) => scope.kind === "layer")?.scope;

  return eligible.filter(({ scope }) => (scope.kind !== "region" || scope === region) && (scope.kind !== "layer" || scope === layer)).flatMap((registration) => registration.actions.map((binding) => {
    const captured = binding.capture(focus);
    const leader = "press" in binding.action;

    const available = () => registrations.includes(registration) && captured.available();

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
