import { plainFailure } from "../app/refusalCopy";
import { CopyButton } from "../ui/CopyButton";
import { dismissable } from "../ink/recovery";
import { StateMark } from "../ink/StateMark";
import { StatusNote } from "../ink/MountedLine";
import { createMessageToast } from "../ink/messageToast";
import "./import.css";
import { createSignal, For, onCleanup, onSettled, Show } from "solid-js";
import type { ImportPeriod } from "@contracts/project/ImportPeriod";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { useConnectedProject } from "../state/connectedProject";
import { createMountedRows, rowKey } from "../ui/RowCollection";
import { Checkbox } from "../ui/Checkbox";
import { SettingsGroup, SettingsShell } from "../settings/SettingsShell";
import { Disclosure } from "../ui/Disclosure";

const PERIODS: readonly ImportPeriod[] = ["day", "week", "month"];

/** U2875d: the Project's `Import Claude Code` panel. Opening discovers; nothing submits until `Import` is pressed, and a restored selection waits for a fresh discovery to match it. */
export const ImportPanel = (props: { onClose: () => void }) => {
  const { app, importing: state, drafts, project, rail, daemonExit, now, events } = useConnectedProject();
  const [copyFailure, failCopy] = createSignal<string | null>(null);

  onSettled(() => { if (!state.loading() && state.discovery() === null) void state.refresh(); });

  const release = drafts.editor({ surface: "import", object: project.path, recipient: null });
  onCleanup(release);
  onCleanup(events.subscribe(event => {
    if (state.listingAgent() && event.name === "rail.changed" && event.actor.id === state.listingAgent()) void state.refresh();
  }));
  const listing = () => rail.nodes.find(node => node.id === state.listingAgent());
  const period = state.period;
  const wanted = state.selected;
  const found = state.discovery;
  const failure = state.failure;
  const refused = state.failed;
  const uncertain = () => !state.verified() && [...refused().values()].some(failure => copy.importRowRefusal(failure) === null);
  const [restoredDismissed, setRestoredDismissed] = createSignal(false);

  createMessageToast({ started: true, notice: true, get message() { return !restoredDismissed() && !state.hasConflict() && !state.verified() && wanted().size > 0 ? copy.importRestored(wanted().size) : null; }, dismiss: () => setRestoredDismissed(true) });

  const line = dismissable(() => failure() ?? (state.restoreFailure() || state.retentionFailure() ? `${state.restoreFailure() ? copy.importRestoreFailure : copy.importRetentionFailure} ${copy.importRetentionRecovery}` : null) ?? (uncertain() ? copy.importUnconfirmed : null));
  const pending = state.pending;

  createMessageToast({ started: true, get message() { return state.startFailure(); }, dismiss: state.dismissStartFailure });

  createMessageToast({
    started: true,
    get message() { return line.message(); },
    dismiss: line.dismiss,
    get recover() { return failure() ? { run: () => state.refresh() } : state.restoreFailure() || state.retentionFailure() ? { run: state.retryStorage, label: copy.retryStorage } : undefined; },
  });

  createMessageToast({ started: true, get message() { return copyFailure(); }, dismiss: () => failCopy(null) });

  const conflict = dismissable(() => state.hasConflict() ? copy.importConflictExplanation : null);
  createMessageToast({ started: true, get message() { return conflict.message(); }, dismiss: conflict.dismiss });

  const choose = state.setPeriod;
  const confirm = state.confirm;

  const toggle = (source: string) => {
    const candidate = found()?.candidates.find(candidate => candidate.source === source);

    if (candidate) void state.choose(source, candidate.title, candidate.revision, !wanted().has(source));
  };

  const content = createMountedRows(() => (found()?.candidates ?? []).map(candidate => ({ value: candidate.source, label: candidate.title || copy.importUnnamed })), {
    onActivate: toggle,
  }, {
    selectedValues: () => [...wanted().keys()],
    isSelected: value => value !== null && wanted().has(value),
    isEmpty: () => wanted().size === 0,
    clear: () => { void state.selectSources([]); },
    setSelectedValues: values => { void state.selectSources(values); },
    replace: value => { void state.selectSources(value === null ? [] : [value]); },
    toggle,
  });

  const dismiss = () => { if (!pending()) props.onClose(); };

  return (
    <SettingsShell heading={copy.importTitle} onClose={dismiss}>
      <div class="import-content">
      <SettingsGroup name={copy.importPrompt}>
        <div class="import-instructions">
          <textarea rows={1} class="import-prompt field-frame" aria-label={copy.importPrompt} value={state.prompt()} spellcheck="false" autocorrect="off" autocapitalize="off" onInput={event => void state.setPrompt(event.currentTarget.value)} />
          <BusyButton kind="quiet" busy={state.starting()} disabled={daemonExit() !== null || pending() || state.prompt().trim().length === 0} busyLabel={copy.starting} onClick={() => state.start()}>{copy.importStart}</BusyButton>
        </div>
      </SettingsGroup>
      <SettingsGroup name={copy.importPeriod}>
          <div role="group" aria-label={copy.importPeriod} class="import-period">
            <For each={PERIODS}>{(each) => (
              <button type="button" data-button="quiet" aria-pressed={period() === each ? "true" : "false"} onClick={() => choose(each)}>
                {copy.importPeriodName(each)}
              </button>
            )}</For>
          </div>
      </SettingsGroup>
      <SettingsGroup name={copy.importResults}><div class="import-panel">
          <StateMark text={state.listingAgent() && !found()?.candidates.length ? copy.importListing(listing()?.name ?? copy.importAgentName) : line.message() || state.hasConflict() || (!state.verified() && wanted().size > 0) ? null : state.loading() ? copy.importLooking : found()?.candidates.length === 0 ? copy.importNone : null} />
          <Show when={state.hasConflict()}>
            <section class="import-recovery" aria-label={copy.importChoices}>
              <For each={state.choices()}>{(choice, at) => (
                <section aria-label={copy.importChoice(at() + 1)}>
                  <p>{copy.importPeriodName(choice.period)}</p><p>{choice.prompt}</p>
                  <ul><For each={choice.sources}>{(_source, index) => <li>{choice.titles?.[index()] || copy.importUnnamed}</li>}</For></ul>
                  <div class="import-actions">
                    <CopyButton app={app} text={JSON.stringify(choice, null, 2)} onSuccess={() => failCopy(null)} onFailure={error => failCopy(copy.copyDraftFailure(error instanceof Error ? plainFailure(error) : String(error)))}>{copy.copy}</CopyButton>
                    <button type="button" data-button="quiet" disabled={pending()} onClick={() => state.restoreChoice(choice.revision)}>{copy.importOpenChoice(at() + 1)}</button>
                    <button type="button" data-button="quiet" disabled={pending()} onClick={() => state.discardChoice(choice.revision)}>{copy.importDiscardChoice(at() + 1)}</button>
                  </div>
                </section>
              )}</For>
            </section>
          </Show>
          <Show when={found()}>
            {(result) => <>
              <ul class="import-list" aria-label={copy.importResults}>
                <For each={result().candidates}>{(candidate) => {
                  const head = content.track(candidate.source);

                  return (
                  <li class="import-candidate">
                    <Checkbox class="import-check" controlRef={head} onKeyDown={rowKey} onClickCapture={event => {
                      if (event.ctrlKey || !event.metaKey && !event.shiftKey) return;
                      event.preventDefault(); event.stopPropagation();
                      // Let the canceled click settle before the retained choice is clicked again.
                      queueMicrotask(() => content.click(event));
                    }} checked={wanted().has(candidate.source)} onCheckedChange={(checked) => state.choose(candidate.source, candidate.title, candidate.revision, checked)}>
                      <span class="import-title">{candidate.title || copy.importUnnamed}</span>
                      <span class="import-meta">
                        <span class="import-cwd"><bdi>{copy.importLocation(candidate.cwd, project.name)}</bdi></span>
                        <time datetime={new Date(Number(candidate.last_activity_ms)).toISOString()}>{copy.importAge(Math.max(0, Math.floor((now() - Number(candidate.last_activity_ms)) / 60000)))}</time>
                        <StatusNote text={refused().get(candidate.source) ? (copy.importRowRefusal((refused().get(candidate.source))!)) : null} />
                      </span>
                    </Checkbox>
                    <CopyButton app={app} text={JSON.stringify({ ...candidate, error: refused().get(candidate.source) ?? null, last_activity_ms: candidate.last_activity_ms.toString() }, null, 2)} onSuccess={() => failCopy(null)} onFailure={error => failCopy(copy.copyDraftFailure(error instanceof Error ? plainFailure(error) : String(error)))}>{copy.copy}</CopyButton>
                  </li>
                  );
                }}</For>
                <For each={[...refused()].filter(([source]) => !result().candidates.some((candidate) => candidate.source === source))}>{([source, reason]) => <li class="import-candidate"><div class="import-text"><span class="import-title">{wanted().get(source)?.title ?? copy.importUnnamed}</span><StatusNote text={copy.importRowRefusal(reason)} /></div><CopyButton app={app} text={JSON.stringify({ source, error: reason }, null, 2)} onSuccess={() => failCopy(null)} onFailure={error => failCopy(copy.copyDraftFailure(error instanceof Error ? plainFailure(error) : String(error)))}>{copy.copy}</CopyButton></li>}</For>
              </ul>
              <Show when={result().excluded.length > 0}>
                <Disclosure class="import-excluded" label={copy.importNotImportable(result().excluded.length)}>
                  <ul class="import-list">
                    <For each={result().excluded}>{(excluded) => <li class="import-candidate">
                      <div class="import-text"><span class="import-title">{excluded.title ?? (excluded.last_activity_ms === null ? copy.importUnnamed : new Date(Number(excluded.last_activity_ms)).toLocaleString())}</span>
                      <span class="import-meta">{copy.importExcludedReason(excluded.cause)}</span></div>
                      <CopyButton app={app} text={JSON.stringify({ ...excluded, last_activity_ms: excluded.last_activity_ms?.toString() ?? null }, null, 2)} onSuccess={() => failCopy(null)} onFailure={error => failCopy(copy.copyDraftFailure(error instanceof Error ? plainFailure(error) : String(error)))}>{copy.copy}</CopyButton>
                    </li>}</For>
                  </ul>
                </Disclosure>
              </Show>
            </>}
          </Show>
      </div></SettingsGroup>
      </div>
          <p class="import-words">
            <span class="import-actions">
              <BusyButton kind="primary" class="word import-confirm" disabled={daemonExit() !== null || pending() || state.starting() || !state.verified() || wanted().size === 0} busyLabel={copy.importing} onClick={() => confirm()}>
                {copy.importConfirm(wanted().size)}
              </BusyButton>
            </span>
          </p>
    </SettingsShell>
  );
};
