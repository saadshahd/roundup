import { MessageBody, type Candidate } from "../ink/messageToast";
import type { ActivationSource } from "../keys/registry";
import { createEventListener } from "@solid-primitives/event-listener";
import { createMemo, createSignal, getOwner, onCleanup, runWithOwner, type Accessor } from "solid-js";
import type { MessageCard } from "../ink/messageToast";
import type { Kind } from "@contracts/Kind";
import { copy } from "./copy";
import { logFailure } from "../app/log";
import { createToast } from "../ui/Toast";
import { KindGlyph } from "../ink/KindGlyph";
import type { Chime } from "./chime";

const MOST_SHOWN = 3;

const CHIME_GAP_MS = 1000;

/** U9681a: how often queued Toasts look again at whether the user is still busy; no timer runs with none queued. */
const BUSY_POLL_MS = 250;

/** U9681a: `needs-you` first, then `error`, then a changed Todo. */
const importance = (candidate: Candidate): number => (candidate.kind === "needs-you" ? 0 : candidate.kind === "error" ? 1 : 2);

/** U3790: a failure stays longer than a notice, so its Retry can be reached; it leaves sooner when its item is deleted or saved, or the user closes it. */
const FAILURE_MS = 10_000;

/** The failure line's card identity; like the summary, no Candidate owns it. */
const FAILURE = "failure";

/** U8004d: a message of work the user did not start shows nothing; the App log keeps it. */
const unstarted = (id: string): (() => void) => {
  logFailure(copy.unstartedLog, id);

  return () => {};
};

/** The summary card's identity; it is the one Toast no Candidate owns. */
const MORE = "more";

export type { Candidate };

type Entry = Candidate & { id: string };

export type ToastQueue = {
  /** The shared Toast the layer renders; the Toast owns every card's lifetime and hover pausing. */
  toast: ReturnType<typeof createToast>;
  /** How many cards show, so the layer re-measures only when they change. */
  shown: Accessor<number>;
  /** U80's one failure line: a card of its own; P3557c clears it with its item. */
  failure: Accessor<string | null>;
  /** P3557c: the item was deleted or saved; its failure, and no other, clears. */
  settle(item: string): void;
  push(candidate: Candidate): void;
  /** U5501: discard visible and away-queued output belonging to this Agent. */
  suppress(key: string): void;
  withdraw(item: string): void;
  /** A Toast for something the user just did; it makes no sound and is never suppressed for the selected Agent. */
  notify(candidate: Candidate): void;
  /** U7310d: the card of a message a view shows beside its content, in place of a line in the view. The returned call takes the card down when the message clears. */
  message(card: MessageCard): () => void;
};


const card = (entry: Entry) => ({
  id: entry.id,
  type: entry.kind === "error" ? ("error" as const) : undefined,
  label: entry.name === "" ? entry.line : entry.line === "" ? entry.name : copy.toastLine(entry.name, entry.line),
  glyph: <KindGlyph kind={entry.kind} decorative />,
  name: entry.name,
  content: entry.line,
});

/** Same Project/scope/read replaces its cause and item; other owners stay independent. */
const failureCard = (toast: ReturnType<typeof createToast>, entry: Entry, message: string) => {
  const id = JSON.stringify([FAILURE, entry.project ?? "", "item", "read"]);

  toast.remove(id);

  return { id, show: () => toast.show({ id, name: "", content: "", body: () => <MessageBody message={message} dismiss={() => toast.dismiss(id)} />, duration: FAILURE_MS, extra: true }) };
};

/** U7310d: a message card's returned call takes it down and forgets its close handler. */
const showMessage = (toast: ReturnType<typeof createToast>, messages: Map<string, () => void>, texts: Map<string, string>, { id, body, closed, started, timed, text }: MessageCard) => {
  if (!started) return unstarted(id);

  toast.remove(id);

  const same = text === undefined ? undefined : texts.get(text);

  if (same !== undefined && same !== id) {
    messages.delete(same);
    toast.remove(same);
  }

  if (text !== undefined) texts.set(text, id);

  messages.set(id, closed);
  toast.show({ id, name: "", content: "", body, extra: true, duration: timed ? undefined : FAILURE_MS });

  return () => {
    if (text !== undefined && texts.get(text) === id) texts.delete(text);

    messages.delete(id);
    toast.remove(id);
  };
};

/** U9681a/b: Toasts waiting while the user is busy in the centre, shown one at a time: one card while busy, up to the limit after, most important first and the oldest among equals. A gone target shows nothing (U6249c). With none waiting, no timer runs. */
const createHold = (busy: () => boolean, room: (busy: boolean) => number, show: (candidate: Candidate) => void) => {
  const queued = new Map<string, { candidate: Candidate; at: number }>();
  let poll: ReturnType<typeof setTimeout> | undefined;
  let next = 0;

  const release = () => {
    clearTimeout(poll);
    poll = undefined;

    for (const [key, { candidate }] of queued) if (candidate.gone?.()) queued.delete(key);

    while (room(busy()) > 0) {
      const [first] = [...queued].sort(([, a], [, b]) => importance(a.candidate) - importance(b.candidate) || a.at - b.at);

      if (!first) break;

      queued.delete(first[0]);
      show(first[1].candidate);
    }

    if (queued.size > 0 && busy()) poll = setTimeout(release, BUSY_POLL_MS);
  };

  onCleanup(() => clearTimeout(poll));

  return {
    release,
    drop: (match: (candidate: Candidate) => boolean) => {
      for (const [key, { candidate }] of queued) if (match(candidate)) queued.delete(key);
    },
    hold: (candidate: Candidate) => {
      next += 1;
      queued.set(candidate.key, { candidate, at: next });
      release();
    },
  };
};

/** The newest two Entries show and, past three, one summary card stands for the rest. The summary is the oldest card, so it rests last; its count changes in place, since showing it again would restart its time (UNL2a). */
const placement = (all: readonly Entry[], displayed: ReadonlySet<string>) => {
  const hidden = all.length > MOST_SHOWN ? all.length - (MOST_SHOWN - 1) : 0;
  const cards = hidden > 0 ? all.slice(0, MOST_SHOWN - 1) : all;
  const summarised = hidden > 0 && displayed.has(MORE);
  const staying = new Set(hidden > 0 && !summarised ? [] : [...cards.map((entry) => entry.id), ...(summarised ? [MORE] : [])]);

  return { hidden, cards, summarised, leaving: [...displayed].filter((id) => !staying.has(id)) };
};

/** U410 to U414. Event policy lives here: queued Toasts while away, coalescing by Agent, the summary card and the one-per-second sound. Lifetimes belong to the shared Toast; with nothing pushed, nothing runs. */
export const createToastQueue = (inFront: () => boolean, chime: Chime, now: () => number = Date.now, busy: () => boolean = () => false): ToastQueue => {
  // `sync` plans from the list straight after a change, before a signal would commit it, so the list lives here and the signal only publishes it.
  let list: readonly Entry[] = [];
  const [published, publish] = createSignal(list);
  // A card's glyph is a component; a notify from an effect's apply has no owner, so cards render under the queue's.
  const owner = getOwner();

  const change = (update: (all: readonly Entry[]) => readonly Entry[]) => {
    list = update(list);
    publish(list);
  };

  const [failure, setFailure] = createSignal<string | null>(null);
  const failures = new Map<string, { item: string; message: string }>();
  const messages = new Map<string, () => void>();
  const texts = new Map<string, string>();
  const kept = new Map<string, Candidate>();
  // Entries whose card is closing stay findable until the next push, for the activation that closed them.
  const known = new Map<string, Entry>();
  const displayed = new Set<string>();
  let lastChime = Number.NEGATIVE_INFINITY;
  let next = 0;
  const [overflow, setOverflow] = createSignal(0, { ownedWrite: true });
  const [listening, setListening] = createSignal(false);

  const toast = createToast({
    limit: MOST_SHOWN,
    newestFirst: true,
    onDismiss: (id) => {
      const closed = messages.get(id);

      if (closed) {
        messages.delete(id);
        closed();

        return;
      }

      if (failures.delete(id)) {
        setFailure([...failures.values()].at(-1)?.message ?? null);

        return;
      }

      displayed.delete(id);

      if (id === MORE) change((all) => all.slice(0, MOST_SHOWN - 1));
      else change((all) => all.filter((entry) => entry.id !== id));

      sync();
      waiting.release();
    },
    onActivate: (id, source) => {
      if (id === MORE || failures.has(id)) return;

      const entry = known.get(id);

      if (!entry) return;

      void Promise.resolve(entry.open(source)).then((message) => {
        if (message === null) settle(entry.item);
        else showFailure(message, entry);
      });
    },
  });

  function settle(item: string) {
    for (const [id, failed] of failures) {
      if (failed.item !== item) continue;
      failures.delete(id);
      toast.remove(id);
    }

    setFailure([...failures.values()].at(-1)?.message ?? null);
  }

  function showFailure(message: string, entry: Entry) {
    const card = failureCard(toast, entry, message);

    failures.delete(card.id);
    failures.set(card.id, { item: entry.item, message });
    setFailure(message);
    card.show();
  }

  const shown = createMemo(() => Math.min(published().length, MOST_SHOWN));

  function sync() {
    runWithOwner(owner, placeCards);
  }

  function placeCards() {
    const { hidden, cards, summarised, leaving } = placement(list, displayed);

    for (const id of leaving) {
      displayed.delete(id);
      toast.remove(id);
    }

    setOverflow(hidden);

    if (hidden > 0 && !summarised) {
      toast.show({ id: MORE, name: "", content: <>{copy.toastOverflow(overflow())}</> });
      displayed.add(MORE);
    }

    for (const entry of [...cards].reverse()) {
      if (displayed.has(entry.id)) continue;

      displayed.add(entry.id);
      toast.show(card(entry));
    }
  }

  const waiting = createHold(busy, (isBusy) => (isBusy ? (list.length === 0 && failures.size === 0 ? 1 : 0) : MOST_SHOWN - list.length), (candidate) => show(candidate));

  const show = (candidate: Candidate) => {
    const old = list.find((entry) => entry.key === candidate.key);

    if (old && displayed.delete(old.id)) toast.remove(old.id);

    for (const id of known.keys()) if (!list.some((entry) => entry.id === id)) known.delete(id);

    next += 1;

    const entry = { ...candidate, id: String(next) };

    known.set(entry.id, entry);
    change((all) => [entry, ...all.filter((each) => each.key !== candidate.key)]);
    sync();
  };

  const comeBack = () => {
    if (!inFront()) return;

    setListening(false);

    const waiting = [...kept.values()];

    kept.clear();
    waiting.forEach(admit);
  };

  /** U9681a: while the user is busy a Toast waits in the hold; otherwise it shows. */
  const admit = (candidate: Candidate) => {
    if (busy()) waiting.hold(candidate);
    else show(candidate);
  };

  createEventListener(window, () => listening() ? "focus" : [], comeBack);
  createEventListener(document, () => listening() ? "visibilitychange" : [], comeBack);

  const drop = (match: (candidate: Candidate) => boolean) => {
    for (const [key, candidate] of kept) if (match(candidate)) kept.delete(key);

    waiting.drop(match);

    for (const entry of list.filter(match)) {
      displayed.delete(entry.id);
      known.delete(entry.id);
      toast.remove(entry.id);
    }

    change((all) => all.filter((entry) => !match(entry)));
    sync();
  };

  const sound = () => {
    const at = now();

    if (at - lastChime < CHIME_GAP_MS) return;

    lastChime = at;
    chime();
  };

  return {
    toast,
    shown,
    failure,
    settle,
    suppress: (key) => drop((candidate) => candidate.key === key),
    withdraw: (item) => drop((candidate) => candidate.item === item),
    notify: (candidate) => show(candidate),
    message: (card) => showMessage(toast, messages, texts, card),
    push: (candidate) => {
      if (inFront()) {
        if (candidate.selected) return;

        admit(candidate);
      } else {
        kept.set(candidate.key, candidate);
        setListening(true);
      }

      if (!candidate.silent && !busy()) sound();
    },
  };
};
