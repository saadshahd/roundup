import * as v from "valibot";
import PQueue from "p-queue";
import { For, Show, createMemo, createSignal, onSettled } from "solid-js";
import type { RoleModels } from "@contracts/project/RoleModels";
import type { EngineOffer } from "@contracts/project/EngineOffer";
import { copy } from "./copy";
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";
import { SettingsGroup } from "./SettingsShell";
import { markControl } from "./place";
import { ConnectedProjectContext, useConnectedProject, type ConnectedProject } from "../state/connectedProject";
import { failureOf } from "../app/failureOf";
import { Tabs } from "../ui/Tabs";
import { Checkbox } from "../ui/Checkbox";
import { createDraftField } from "../state/draftField";
import { Combobox } from "../ui/Combobox";
import { Field } from "../ui/Field";

/** a whole number of 1 or more, else `null`. */
const capOf = (text: string): number | null => /^\d+$/.test(text.trim()) && Number(text) >= 1 ? Number(text) : null;

/** U7887a: the Project page of Settings, for the connection it sits in: the `Workstreams at once` cap.
 * The cap: Enter or blur with a changed value, or the `No limit` toggle, is one `project.setWorkstreamCap`; a bad entry is refused in the field and calls nothing. */
export const ProjectPage = () => {
  const { app, drafts } = useConnectedProject();
  const schema = v.object({ text: v.string() });
  drafts.validate("settings", schema);
  const destination = { surface: "settings", object: "workstreamCap", recipient: null };
  const field = createDraftField(drafts, destination, schema);
  const draft = () => drafts.list().findLast(entry => entry.destination.surface === "settings" && entry.destination.object === "workstreamCap");
  onSettled(() => drafts.editor(destination));
  const [saved, setSaved] = createSignal<number | null>(null);
  const [text, setText] = createSignal("1");
  const [failure, setFailure] = createSignal<string | null>(null);

  const [savedCheck, setSavedCheck] = createSignal<string | null | undefined>(undefined);
  const [checkText, setCheckText] = createSignal("");
  const [checkFailure, setCheckFailure] = createSignal<string | null>(null);

  const [models, setModels] = createSignal<readonly RoleModels[]>([]);
  const [engines, setEngines] = createSignal<readonly EngineOffer[]>([]);
  const roles = createMemo(() => models().map(entry => entry.role));

  // Each opening reads the current cap and Models.
  onSettled(() => void (async () => {
    const offered = await failureOf(async () => { setEngines((await app.rpc("models.list", null)).engines); });

    if (offered !== null) setFailure(offered);

    const message = await failureOf(async () => {
      const project = await app.rpc("project.get", null);
      const cap = project.workstreamCap;

      setModels(project.models.roles);
      setSavedCheck(project.worktrees.check);
      setCheckText(project.worktrees.check ?? "");
      setSaved(cap);
      setText(String(draft()?.value.text ?? cap ?? 1));
    });

    if (message !== null) setFailure(message);
  })());

  let saving = false;

  const save = async (cap: number | null) => {
    if (saving) return;

    saving = true;
    setFailure(null);
    const revision = draft()?.revision;
    const message = await failureOf(() => app.rpc("project.setWorkstreamCap", { cap }));

    saving = false;

    if (message !== null) return setFailure(message);

    const current = draft()?.revision;

    if (revision) drafts.discard(revision);
    setSaved(cap);

    if (current === revision) setText(String(cap ?? text()));
  };

  // U8336: each choice commits the Models whole, one after another in the order made; a refused one shows and the Daemon's own Models come back.
  const committing = new PQueue({ concurrency: 1 });

  const chooseModels = (role: string, patch: Partial<RoleModels>) => {
    const next = models().map(entry => entry.role === role ? { ...entry, ...patch } : entry);

    setModels(next);
    void committing.add(async () => {
      const message = await failureOf(() => app.rpc("project.setModels", { roles: next }));

      if (message === null) return;

      setFailure(message);
      await failureOf(async () => { setModels((await app.rpc("project.get", null)).models.roles); });
    });
  };

  let savingCheck = false;

  const commitCheck = async () => {
    if (savingCheck || savedCheck() === undefined) return;

    const next = checkText().trim() === "" ? null : checkText();

    if (next === savedCheck()) return setCheckFailure(null);

    savingCheck = true;
    setCheckFailure(null);
    const message = await failureOf(() => app.rpc("project.setWorktrees", { on: null, check: next }));

    savingCheck = false;

    if (message === null) return setSavedCheck(next);

    setCheckFailure(message);
    setCheckText(savedCheck() ?? "");
  };

  const commit = () => {
    if (saved() === null) return;

    const cap = capOf(text());

    if (cap === null) return setFailure(copy.capRefusal);

    if (cap !== saved()) void save(cap);
    else setFailure(null);
  };

  const draftLine = dismissable(() => {
    const problem = drafts.problem();

    return problem ? copy.draftRetention(copy.settingsProject, copy.workstreams, problem.cause) : null;
  });

  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });
  createMessageToast({ started: true, get message() { return draftLine.message(); }, dismiss: draftLine.dismiss, recover: { run: () => drafts.retry(), label: copy.storageRetry } });

  const capField = () => markControl("workstreams", () => <label class="app-dialog-field">
      <span>{copy.runAtMost}</span>
      <textarea class="field-frame" rows={1} inputmode="numeric" aria-label={copy.workstreamsAtOnce} value={text()} disabled={saved() === null}
        onInput={event => {
          const input = event.currentTarget;
          setText(input.value);
          field.keep({ text: input.value }, { start: input.selectionStart, end: input.selectionEnd, direction: input.selectionDirection });
        }} onBlur={commit}
        onKeyDown={event => { if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); commit(); } }} />
      <span>{copy.workstreamsAtOnce}</span>
    </label>);

  const defaults = [{ value: "", label: copy.modelDefault }];

  const roleLabels = new Map([["door", copy.roleDoor], ["subagent", copy.roleSubagent]]);

  const roleLabel = (role: string) => roleLabels.get(role) ?? role;

  const chosen = (role: string) => models().find(entry => entry.role === role);

  const offerOf = (role: string) => engines().find(item => item.id === chosen(role)?.engine);

  const modelRow = (role: string) => (
    <div class="settings-models-row" role="group" aria-label={roleLabel(role)}>
      <span class="settings-models-role">{roleLabel(role)}</span>
      <Combobox.Picker label={`${roleLabel(role)} ${copy.engine}`} value={chosen(role)?.engine ?? ""}
        items={[...defaults, ...engines().map(item => ({ value: item.id, label: item.label }))]}
        onSelect={engine => chooseModels(role, { engine: engine || null, model: null, effort: null })} />
      <Show when={offerOf(role)?.models.length} fallback={<span />}><Combobox.Picker label={`${roleLabel(role)} ${copy.model}`} value={chosen(role)?.model ?? ""}
        items={[...defaults, ...(offerOf(role)?.models ?? []).map(item => ({ value: item.id, label: item.label }))]}
        onSelect={model => chooseModels(role, { model: model || null })} /></Show>
      <Show when={offerOf(role)?.efforts.length} fallback={<span />}><Combobox.Picker label={`${roleLabel(role)} ${copy.effort}`} value={chosen(role)?.effort ?? ""}
        items={[...defaults, ...(offerOf(role)?.efforts ?? []).map(item => ({ value: item.id, label: item.label }))]}
        onSelect={effort => chooseModels(role, { effort: effort || null })} /></Show>
    </div>
  );

  return <>
    <SettingsGroup name={copy.workstreams}><div class="app-dialog-form settings-project-form">
      {capField()}
      <Checkbox class="app-dialog-checkbox" checked={saved() === null} onCheckedChange={checked => void save(checked ? null : (capOf(text()) ?? 1))}>{copy.noLimit}</Checkbox>
    </div></SettingsGroup>
    <SettingsGroup name={copy.worktreesGroup}><div class="app-dialog-form settings-project-form">
      <label class="app-dialog-field">
        <span>{copy.checkField}</span>
        <textarea class="field-frame" rows={1} aria-label={copy.checkField} value={checkText()} disabled={savedCheck() === undefined}
          onInput={event => setCheckText(event.currentTarget.value)} onBlur={() => void commitCheck()}
          onKeyDown={event => { if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); void commitCheck(); } }} />
      </label>
      <Show when={checkFailure()}>{line => <span role="alert">{line()}</span>}</Show>
    </div></SettingsGroup>
    <Show when={roles().length}><SettingsGroup name={copy.modelsGroup}><div class="settings-models-row settings-models-head" aria-hidden="true"><span /><span>{copy.engine}</span><span>{copy.model}</span><span>{copy.effort}</span></div><For each={roles()}>{modelRow}</For></SettingsGroup></Show>
  </>;
};

/** U7887c: the Project page's content, for the Project the page is about. */
export const ProjectContent = (props: { connection: ConnectedProject | undefined }) => (
  <Show when={props.connection} keyed>{open => <ConnectedProjectContext value={open}><ProjectPage /></ConnectedProjectContext>}</Show>
);

/** U7887c: the Project page's tab and its content, offered while a Project is viewed. */
export const ProjectTab = (props: { viewed: string | null }) => (
  <Show when={props.viewed}>
    <div class="settings-category" aria-hidden="true">{copy.settingsProject}</div>
    <Tabs.Trigger value={copy.settingsProject}>{copy.settingsProject}</Tabs.Trigger>
  </Show>
);
