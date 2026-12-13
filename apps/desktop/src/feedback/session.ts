import { plainFailure } from "../app/refusalCopy";
import { createEffect, createSignal, onCleanup, untrack } from "solid-js";
import type { Check } from "@contracts/feedback/Check";
import type { Filed } from "@contracts/feedback/Filed";
import type { App, AppSeam, FeedbackFacts } from "../app/seam";
import { CHORDS } from "../keys/chords";
import { registerKeys } from "../keys/registry";
import { useConnectedProject } from "../state/connectedProject";
import type { ToastQueue } from "../toasts/queue";
import { applying } from "../app/pending";
import { unknownOutcomeLine } from "../app/failureOf";
import { copy } from "./copy";
import { browserUrl, versionsText } from "./facts";
import { requested, takeRequest, type Seed } from "../feedbackRequest";

/** What the dialog reports about this App, read before it opens: the facts and the engines found. */
type Opened = { facts: FeedbackFacts | null; engines: string[] };

/** One engine's `name version` line, or none when it is not installed or its lookup fails. */
const engineLine = async (name: string, find: () => Promise<{ version: string } | null>): Promise<string[]> => {
  try {
    const found = await find();

    return found ? [`${name} ${found.version}`] : [];
  } catch (error) {
    if (!(error instanceof Error)) throw error;

    return [];
  }
};

/** The App's facts, or none when the read fails or the seam has none. */
const factsOf = async (app: Pick<App, "feedbackFacts">): Promise<FeedbackFacts | null> => {
  try {
    return app.feedbackFacts ? await app.feedbackFacts() : null;
  } catch (error) {
    if (!(error instanceof Error)) throw error;

    return null;
  }
};

/** FB12: the App's facts and the engines' versions; a failed read leaves its part out and the dialog still opens. */
const readFacts = async (app: Pick<App, "feedbackFacts" | "claudeBinary" | "opencodeBinary">): Promise<Opened> => {
  const [facts, claude, opencode] = await Promise.all([
    factsOf(app),
    engineLine("claude", () => app.claudeBinary()),
    engineLine("opencode", () => app.opencodeBinary()),
  ]);

  return { facts, engines: [...claude, ...opencode] };
};

/** Opens `url`; the line saying why it did not open, or null. */
const openUrl = async (app: Pick<App, "openTarget">, url: string): Promise<string | null> => {
  try {
    await app.openTarget({ kind: "url", url });

    return null;
  } catch (error) {
    if (!(error instanceof Error)) throw error;

    return plainFailure(error);
  }
};

/** The text a seed opens the dialog with, or null when there is nothing to open. */
const seeded = async (app: Pick<AppSeam, "rpc">, seed: Seed | undefined) => {
  if (seed?.kind === "error") return { text: seed.text, agent: null, issue: undefined };

  if (seed?.kind !== "draft") return { text: "", agent: null, issue: undefined };

  const draft = await app.rpc("feedback.draftGet", { agent: seed.agent });

  return draft && { text: draft.text, agent: seed.agent, issue: draft.issue };
};

/** U7210a to U7210e: a request reads the facts, then opens the dialog; Send files one Issue and closes it, a failure keeps it open with the text. */
export const createFeedbackSession = (props: {
  notify: ToastQueue["notify"];
}) => {
  const { app, project } = useConnectedProject();
  const [opened, setOpened] = createSignal<Opened | null>(null);
  const [reading, setReading] = createSignal(false);
  const [check, setCheck] = createSignal<Check | null>(null);
  const [checkFailure, setCheckFailure] = createSignal<string | null>(null);
  const [text, setText] = createSignal("");
  const [sending, setSending] = createSignal(false);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [unconfirmed, setUnconfirmed] = createSignal<string | null>(null);
  /** AF2: the Agent whose draft the dialog holds, and the Issue it names. */
  const [agent, setAgent] = createSignal<string | null>(null);
  const [issue, setIssue] = createSignal<number | undefined>(undefined);

  const versions = () =>
    versionsText(opened()?.facts ?? null, check()?.herdrCore, opened()?.engines ?? []);

  /** The line saying why Send is not offered, once `gh` is known. */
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

    props.notify({ key, item: key, project: project.path, selected: false, ...candidate });
  };

  const filed = (issue: Filed) =>
    notify({ kind: "done", name: copy.filed(issue.number), line: copy.openIssue, open: () => openUrl(app, issue.url) });

  /** AF2: the draft is gone once the dialog closes or its Send went through; a failed Send keeps it. */
  const discard = () => {
    const id = agent();

    setAgent(null);

    if (id !== null) void app.rpc("feedback.draftDiscard", { agent: id }).catch((error: Error) => setFailure(plainFailure(error)));
  };

  const begin = async (seed?: Seed) => {
    if (opened() !== null || reading()) return;

    setReading(true);
    setCheck(null);
    setCheckFailure(null);
    // `gh` is asked while the facts are read, so the dialog opens knowing what it can send.
    void app.rpc("feedback.check", null).then(setCheck, (error: Error) => setCheckFailure(plainFailure(error)));
    const [taken, start] = await Promise.all([readFacts(app), seeded(app, seed)]);

    setReading(false);

    if (!start) return;

    setText(start.text);
    setAgent(start.agent);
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
  onCleanup(untrack(() => app.onFeedback(begin)));
  // AF2, AF5: a Rail mark or a Report… asks for the dialog with text in it.
  createEffect(requested, request => {
    if (request) void begin(takeRequest() ?? undefined);
  });

  const canSend = () =>
    opened() !== null &&
    !sending() &&
    unconfirmed() === null &&
    text().trim() !== "" &&
    (check() !== null || checkFailure() !== null);

  /** AF6: with no usable `gh` the browser files it; the Daemon runs nothing. */
  const sendInBrowser = async (current: Opened) => {
    setSending(true);

    const line = await openUrl(app, browserUrl(text(), versions(), check()?.diagnostics ?? "", issue()));

    setSending(false);

    if (line !== null) return setFailure(line);

    discard();

    if (opened() === current) setOpened(null);
  };

  const send = async () => {
    const current = opened();

    if (!current || !canSend()) return;

    if (blocked() !== null) return sendInBrowser(current);

    const number = issue();
    const params: Parameters<typeof app.rpc<"feedback.send">>[1] = { text: text(), versions: versions(), diagnostics: check()?.diagnostics ?? "", ...(number !== undefined && { issue: number }) };

    setSending(true);
    setFailure(null);
    setUnconfirmed(null);

    const outcome = await applying(() => app.rpc("feedback.send", params));

    if (outcome.kind === "applied") {
      // A dialog cancelled meanwhile, or opened again since, is not this one's to close.
      if (opened() === current) setOpened(null);
      discard();
      filed(outcome.value);

      return;
    }

    if (!(outcome.thrown instanceof Error)) throw outcome.thrown;

    // An unknown outcome says so, as a notice, and leaves Send disabled, not busy, so no second submit files a duplicate.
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
      discard();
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
