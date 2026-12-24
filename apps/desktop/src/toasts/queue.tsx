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

const BUSY_POLL_MS = 250;

const importance = (candidate: Candidate): number => (candidate.kind === "needs-you" ? 0 : candidate.kind === "error" ? 1 : 2);

const FAILURE_MS = 10_000;

const FAILURE = "failure";

const unstarted = (id: string): (() => void) => {
  logFailure(copy.unstartedLog, id);

  return () => {};
};

const MORE = "more";

export type { Candidate };

type Entry = Candidate & { id: string };

export type ToastQueue = {
  toast: ReturnType<typeof createToast>;
  shown: Accessor<number>;
  failure: Accessor<string | null>;
  settle(item: string): void;
  push(candidate: Candidate): void;
  suppress(key: string): void;
  withdraw(item: string): void;
  notify(candidate: Candidate): void;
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

const failureCard = (toast: ReturnType<typeof createToast>, entry: Entry, message: string) => {
  const id = JSON.stringify([FAILURE, entry.project ?? "", "item", "read"]);

  toast.remove(id);

  return { id, show: () => toast.show({ id, name: "", content: "", body: () => <MessageBody message={message} dismiss={() => toast.dismiss(id)} />, duration: FAILURE_MS, extra: true }) };
};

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

const createDeferral = (run: () => void) => {
  let holding = 0;
  let stale = false;

  return {
    request: () => {
      if (holding > 0) stale = true;
      else run();
    },
    together: (work: () => void) => {
      holding += 1;

      try {
        work();
      } finally {
        holding -= 1;
      }

      if (holding === 0 && stale) {
        stale = false;
        run();
      }
    },
  };
};

const placement = (all: readonly Entry[], displayed: ReadonlySet<string>) => {
  const hidden = all.length > MOST_SHOWN ? all.length - (MOST_SHOWN - 1) : 0;
  const cards = hidden > 0 ? all.slice(0, MOST_SHOWN - 1) : all;
  const summarised = hidden > 0 && displayed.has(MORE);
  const staying = new Set(hidden > 0 && !summarised ? [] : [...cards.map((entry) => entry.id), ...(summarised ? [MORE] : [])]);

  return { hidden, cards, summarised, leaving: [...displayed].filter((id) => !staying.has(id)) };
};

export const createToastQueue = (inFront: () => boolean, chime: Chime, now: () => number = Date.now, busy: () => boolean = () => false): ToastQueue => {
  let list: readonly Entry[] = [];
  const [published, publish] = createSignal(list);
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

  const placing = createDeferral(() => runWithOwner(owner, placeCards));

  function sync() {
    placing.request();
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
    placing.together(() => waiting.forEach(admit));
  };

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
      if (candidate.soundOnly) {
        if (!(inFront() && candidate.selected) && !candidate.silent && !busy()) sound();

        return;
      }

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
