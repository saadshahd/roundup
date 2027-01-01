import { plainFailure } from "../app/refusalCopy";
import { createEffect, createSignal, onCleanup, untrack, type Accessor } from "solid-js";
import type { Check } from "@contracts/feedback/Check";
import type { Filed } from "@contracts/feedback/Filed";
import type { App, AppSeam, FeedbackFacts } from "../app/seam";
import { CHORDS } from "../keys/chords";
import { registerKeys } from "../keys/registry";
import type { ConnectedProject } from "../state/connectedProject";
import type { ToastQueue } from "../toasts/queue";
import { applying } from "../app/pending";
import { unknownOutcomeLine } from "../app/failureOf";
import { copy } from "./copy";
import { browserUrl, draftText, versionsText } from "./facts";
import { requested, takeRequest, type Seed } from "../feedbackRequest";

type Opened = { facts: FeedbackFacts | null; engines: string[] };

const engineLine = async (name: string, find: () => Promise<{ version: string | null } | null>): Promise<string[]> => {
  try {
    const found = await find();

    return found?.version ? [`${name} ${found.version}`] : [];
  } catch (error) {
    if (!(error instanceof Error)) throw error;

    return [];
  }
};

const factsOf = async (app: Pick<App, "feedbackFacts">): Promise<FeedbackFacts | null> => {
  try {
    return app.feedbackFacts ? await app.feedbackFacts() : null;
  } catch (error) {
    if (!(error instanceof Error)) throw error;

    return null;
  }
};

const readFacts = async (app: Pick<App, "feedbackFacts" | "claudeBinary" | "opencodeBinary">): Promise<Opened> => {
  const [facts, claude, opencode] = await Promise.all([
    factsOf(app),
    engineLine("claude", () => app.claudeBinary()),
    engineLine("opencode", () => app.opencodeBinary()),
  ]);

  return { facts, engines: [...claude, ...opencode] };
};

const openUrl = async (app: Pick<App, "openTarget">, url: string): Promise<string | null> => {
  try {
    await app.openTarget({ kind: "url", url });

    return null;
  } catch (error) {
    if (!(error instanceof Error)) throw error;

    return plainFailure(error);
  }
};

const seeded = async (app: Pick<AppSeam, "rpc"> | undefined, seed: Seed | undefined) => {
  if (seed?.kind === "error") return { text: seed.text, draft: null, issue: undefined };

  if (seed?.kind !== "draft") return { text: "", draft: null, issue: undefined };

  if (!app) return { text: seed.text, draft: null, issue: undefined };

  const draft = await app.rpc("feedback.draftGet", { draft: seed.draft });

  return draft && { text: draftText(seed.text, draft), draft: seed.draft, issue: draft.issue };
};

export const createFeedbackSession = (props: {
  notify: ToastQueue["notify"];
  app: App;
  connection: Accessor<ConnectedProject | undefined>;
  project: Accessor<string>;
}) => {
  const [opened, setOpened] = createSignal<Opened | null>(null);
  const [reading, setReading] = createSignal(false);
  const [check, setCheck] = createSignal<Check | null>(null);
  const [checkFailure, setCheckFailure] = createSignal<string | null>(null);
  const [text, setText] = createSignal("");
  const [sending, setSending] = createSignal(false);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [unconfirmed, setUnconfirmed] = createSignal<string | null>(null);
  const [draft, setDraft] = createSignal<string | null>(null);
  const [issue, setIssue] = createSignal<number | undefined>(undefined);

  const versions = () =>
    versionsText(opened()?.facts ?? null, check()?.herdrCore, opened()?.engines ?? []);

  const blocked = () =>
    checkFailure() ??
    (check()?.gh === "missing"
      ? copy.noGh
      : check()?.gh === "signed-out"
        ? copy.signedOut
        : null);

  const notify = (candidate: {
    name: string;
    line: string;
    kind: "done" | "error" | "idle";
    open: () => Promise<string | null> | string | null;
  }) => {
    const key = `feedback:${crypto.randomUUID()}`;

    props.notify({ key, item: key, project: props.project(), selected: false, ...candidate });
  };

  const filed = (issue: Filed) =>
    notify({ kind: "done", name: copy.filed(issue.number), line: copy.openIssue, open: () => openUrl(props.app, issue.url) });

  const discard = () => {
    const id = draft();

    setDraft(null);

    if (id !== null) void props.connection()?.app.rpc("feedback.draftDiscard", { draft: id }).catch((error: Error) => setFailure(plainFailure(error)));
  };

  const runCheck = () => {
    const live = props.connection()?.app;

    setCheck(null);
    setCheckFailure(null);

    if (!live) return setCheckFailure(copy.noDaemon);

    void live.rpc("feedback.check", null).then(setCheck, (error: Error) => setCheckFailure(plainFailure(error)));
  };

  const begin = async (seed?: Seed) => {
    if (opened() !== null || reading()) return;

    setReading(true);
    runCheck();
    const [taken, start] = await Promise.all([readFacts(props.app), seeded(props.connection()?.app, seed)]);

    setReading(false);

    if (!start) return;

    setText(start.text);
    setDraft(start.draft);
    setIssue(start.issue ?? undefined);
    setSending(false);
    setFailure(null);
    setUnconfirmed(null);
    setOpened(taken);
  };

  registerKeys({ kind: "app" }, [
    {
      action: CHORDS["feedback.open"],
      capture: () => ({
        available: () => opened() === null && !reading(),
        invoke: () => void begin(),
      }),
    },
  ]);
  onCleanup(untrack(() => props.app.onFeedback(begin)));
  createEffect(requested, request => {
    if (request) void begin(takeRequest() ?? undefined);
  });

  createEffect(() => props.connection(), () => {
    if (opened() !== null && !sending()) runCheck();
  });

  const canSend = () =>
    opened() !== null &&
    !sending() &&
    unconfirmed() === null &&
    text().trim() !== "" &&
    (check() !== null || checkFailure() !== null);

  const sendInBrowser = async (current: Opened) => {
    setSending(true);

    const line = await openUrl(props.app, browserUrl(text(), versions(), check()?.diagnostics ?? "", issue()));

    setSending(false);

    if (line !== null) return setFailure(line);

    discard();

    if (opened() === current) setOpened(null);
  };

  const send = async () => {
    const current = opened();

    if (!current || !canSend()) return;

    const live = props.connection()?.app;

    if (blocked() !== null || !live) return sendInBrowser(current);

    const number = issue();
    const params: Parameters<typeof live.rpc<"feedback.send">>[1] = { text: text(), versions: versions(), diagnostics: check()?.diagnostics ?? "", ...(number !== undefined && { issue: number }) };

    setSending(true);
    setFailure(null);
    setUnconfirmed(null);

    const outcome = await applying(() => live.rpc("feedback.send", params));

    if (outcome.kind === "applied") {
      if (opened() === current) setOpened(null);
      discard();
      filed(outcome.value);

      return;
    }

    if (!(outcome.thrown instanceof Error)) throw outcome.thrown;

    setSending(false);

    if (outcome.kind === "pending") {
      const line = unknownOutcomeLine(outcome.error);

      if (opened() !== current) return notify({ kind: "idle", name: copy.unconfirmed, line, open: () => null });

      return setUnconfirmed(line);
    }

    if (opened() !== current) return notify({ kind: "error", name: plainFailure(outcome.error), line: copy.notSent, open: () => null });
    setFailure(plainFailure(outcome.error));
  };

  return {
    isOpen: () => opened() !== null,
    close: () => {
      setOpened(null);
      setDraft(null);
    },
    text,
    setText,
    sending,
    failure,
    unconfirmed,
    setUnconfirmed,
    setFailure,
    check,
    checkFailure,
    versions,
    blocked,
    canSend,
    send,
  };
};
