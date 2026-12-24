import { plainFailure } from "../app/refusalCopy";
import "./FirstRun.css";
import { createMemo, createSignal, For, onSettled, refresh, Show, untrack } from "solid-js";
import { makeEventListener } from "@solid-primitives/event-listener";
import { registerKeys } from "../keys/registry";
import { ariaChord, CHORDS } from "../keys/chords";
import { KeyChip } from "../keys/KeyChip";
import { EmptyState } from "../ink/EmptyState";
import type { App } from "../app/seam";
import { copy } from "./copy";
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";
import { BusyButton } from "../ui/BusyButton";
import { CopyButton } from "../ui/CopyButton";
import { pathLeaf, withHomeAsTilde } from "./projectPath";

const Row = (props: { state: "pass" | "fail" | "optional" | "pending"; mark: string; name: string; text: string; detail?: string | undefined; fix?: { text?: string; command?: string } | undefined; app: App; onFailure: (message: string) => void }) => (
  <li data-state={props.state}>
    <span class="first-run-row"><span>{props.mark}</span> <span>{props.name}</span> <span>{props.text}</span><Show when={props.detail}> <span>{props.detail}</span></Show></span>
    <Show when={props.fix}>{fix => <span class="first-run-fix">
      <Show when={fix().text}><span>{fix().text}</span></Show>
      <Show when={fix().command}>{command => <><code>{command()}</code> <CopyButton app={props.app} text={command()} aria-label={`${copy.copyFix} ${command()}`} onFailure={error => props.onFailure(copy.copyFixFailed(plainFailure(error)))}>{copy.copyFix}</CopyButton></>}</Show>
    </span>}</Show>
  </li>
);

type RowFacts = Pick<Parameters<typeof Row>[0], "state" | "mark" | "text" | "detail" | "fix">;

const UNREAD = "unread" as const;

type Read<Found> = Found | typeof UNREAD;

const claudeRow = (claude: Read<{ path: string; version: string | null } | null>): RowFacts => {
  if (claude === UNREAD) return { state: "pending", mark: "…", text: copy.pending };

  if (!claude) return { state: "fail", mark: "✕", text: copy.notFound, fix: { text: copy.claudeFix } };

  if (claude.version === null) return { state: "pending", mark: "…", text: copy.pending, detail: claude.path };

  return { state: "pass", mark: "✓", text: claude.version, detail: claude.path };
};

const coreRow = (core: Read<string | null>): RowFacts => {
  if (core === UNREAD) return { state: "pending", mark: "…", text: copy.pending };

  return core ? { state: "pass", mark: "✓", text: core } : { state: "fail", mark: "✕", text: copy.notFound, fix: { command: copy.coreInstallCommand } };
};

const ghRow = (gh: boolean | "pending"): RowFacts => {
  if (gh === "pending") return { state: "pending", mark: "…", text: copy.pending };

  if (gh) return { state: "pass", mark: "✓", text: copy.ghSignedIn };

  return { state: "optional", mark: "○", text: copy.ghNotSignedIn, fix: { text: copy.ghNeeds, command: copy.ghAuthCommand } };
};

export const ChooseProject = (props: { app: App; failure: string | null; onOpen: (path: string) => void; onChoose: () => void; onRetry?: (() => void) | undefined }) => {
  const readRecent = () => props.app.recentProjects().then(paths => ({ paths, failure: null })).catch((error: Error) => ({ paths: [], failure: plainFailure(error) }));
  const readOpencode = () => props.app.opencodeBinary().then(value => ({ value, failure: null })).catch((error: Error) => ({ value: null, failure: plainFailure(error) }));
  const recent = createMemo<Awaited<ReturnType<typeof readRecent>> | undefined>(readRecent, { loadingValue: undefined });
  const opencode = createMemo<Awaited<ReturnType<typeof readOpencode>> | undefined>(readOpencode, { loadingValue: undefined });

  const [checks, setChecks] = createSignal<{ claude: Read<{ path: string; version: string | null } | null>; core: Read<string | null>; gh: boolean | "pending" } | undefined>();
  const [running, setRunning] = createSignal(false);
  const [copyFailure, setCopyFailure] = createSignal<string | null>(null);
  const copyLine = dismissable(() => copyFailure());
  let pending = false;

  const check = async () => {
    if (pending) return;

    pending = true;
    setRunning(true);

    const [claude, core, gh] = await Promise.all([
      props.app.claudeBinary().catch(() => UNREAD),
      props.app.updates().then(facts => facts.core?.version ?? null).catch(() => UNREAD),
      props.app.ghStatus().then(status => status === null ? false : status.signedIn ?? "pending" as const).catch(() => "pending" as const),
    ]);

    setChecks({ claude, core, gh });
    pending = false;
    setRunning(false);
  };

  onSettled(() => {
    void check();

    return props.app.onFactsChanged(() => untrack(() => {
      void check();
      void refresh(opencode);
    }));
  });
  makeEventListener(window, "focus", () => void check());

  const showChecklist = () => {
    const now = checks();

    return now !== undefined && (now.claude === null || now.claude === UNREAD || now.claude.version === null || now.core === null || now.core === UNREAD);
  };

  const found = () => {
    const claude = checks()?.claude;

    return claude === UNREAD ? undefined : claude;
  };

  const failureLine = dismissable(() => props.failure);
  const recentLine = dismissable(() => recent()?.failure);
  const opencodeLine = dismissable(() => opencode() && !opencode()!.value ? opencode()!.failure ?? copy.opencodeNotFound : null);

  createMessageToast({ started: true, get message() { return failureLine.message(); }, dismiss: failureLine.dismiss, get recover() { return props.onRetry ? { run: props.onRetry } : undefined; } });
  createMessageToast({ started: true, get message() { return copyLine.message(); }, dismiss: copyLine.dismiss });
  createMessageToast({ started: true, get message() { return recentLine.message(); }, dismiss: recentLine.dismiss, recover: { run: () => refresh(recent) } });
  createMessageToast({ started: true, get message() { return opencodeLine.message(); }, dismiss: opencodeLine.dismiss, recover: { run: () => refresh(opencode) } });

  registerKeys({ kind: "app" }, [{ action: CHORDS["project.choose-folder"], capture: () => ({ available: () => true, invoke: () => props.onChoose() }) }]);

  return (
    <div class="choose-project">
      <Show when={showChecklist() && checks()}>{now => <section aria-labelledby="first-run-welcome">
        <h2 id="first-run-welcome">{copy.welcome}</h2>
        <ul aria-label={copy.checksLabel} class="first-run-checks">
          <Row {...claudeRow(now().claude)} name={copy.claudeName} app={props.app} onFailure={setCopyFailure} />
          <Row {...coreRow(now().core)} name={copy.coreName} app={props.app} onFailure={setCopyFailure} />
          <Row {...ghRow(now().gh)} name={copy.ghName} app={props.app} onFailure={setCopyFailure} />
        </ul>
        <BusyButton kind="quiet" busyLabel={copy.checking} busy={running()} onClick={() => check()}>{copy.checkAgain}</BusyButton>
      </section>}</Show>
      <button class="choose-project-action" data-button="primary" type="button" aria-label={copy.chooseFolder} aria-keyshortcuts={ariaChord(CHORDS["project.choose-folder"])} onClick={() => props.onChoose()}>{copy.chooseFolder}<KeyChip keys={CHORDS["project.choose-folder"].keys} /></button>
      <Show when={recent()?.paths.length}>
        <ul class="recent-projects" aria-label={copy.recentFolders}>
          <For each={recent()?.paths.slice(0, 5)}>{path => <li><button class="recent-project" data-button="quiet" type="button" aria-label={path} onClick={() => props.onOpen(path)}><span class="recent-project-name">{pathLeaf(path)}</span><span class="recent-project-path">{withHomeAsTilde(path)}</span></button></li>}</For>
        </ul>
      </Show>
      <div class="engine-facts">
        <Show when={!showChecklist() && found()}>{value => <Show when={value().version}>{version => <p class="engine-fact">{copy.claudeBinary(version(), value().path)}</p>}</Show>}</Show>
        <Show when={opencode()?.value?.version}>{version => <p class="engine-fact">{copy.opencodeBinary(version(), opencode()!.value!.path)}</p>}</Show>
      </div>
    </div>
  );
};

export const EmptyShelf = () => (
  <>
    <EmptyState art="running" {...{ title: copy.todos }} line={copy.emptyTodosLine} />
    <EmptyState art="reading-side" {...{ title: copy.pads }} line={copy.emptyPadsLine} />
  </>
);
