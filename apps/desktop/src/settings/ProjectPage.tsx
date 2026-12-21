import PQueue from "p-queue";
import { For, Show, createMemo, createSignal, onSettled } from "solid-js";
import type { RoleModels } from "@contracts/project/RoleModels";
import type { EngineOffer } from "@contracts/project/EngineOffer";
import { copy } from "./copy";
import { createMessageToast } from "../ink/messageToast";
import { SettingsGroup } from "./SettingsShell";
import { ConnectedProjectContext, useConnectedProject, type ConnectedProject } from "../state/connectedProject";
import { failureOf } from "../app/failureOf";
import { markControl } from "./place";
import { Tabs } from "../ui/Tabs";
import { Combobox } from "../ui/Combobox";
import { Field } from "../ui/Field";
import { Switch } from "../ui/Switch";

/** U7887a: the Project page of Settings, for the connection it sits in: Worktrees and Models. */
export const ProjectPage = () => {
  const { app } = useConnectedProject();
  const [failure, setFailure] = createSignal<string | null>(null);

  const [worktreesOn, setWorktreesOn] = createSignal<boolean | undefined>(undefined);
  const [savedCheck, setSavedCheck] = createSignal<string | null | undefined>(undefined);
  const [checkText, setCheckText] = createSignal("");

  const [models, setModels] = createSignal<readonly RoleModels[]>([]);
  const [engines, setEngines] = createSignal<readonly EngineOffer[]>([]);
  const roles = createMemo(() => models().map(entry => entry.role));

  // Each opening reads the current Worktrees check and Models.
  onSettled(() => void (async () => {
    const offered = await failureOf(async () => { setEngines((await app.rpc("models.list", null)).engines); });

    if (offered !== null) setFailure(offered);

    const message = await failureOf(async () => {
      const project = await app.rpc("project.get", null);
      setModels(project.models.roles);
      setWorktreesOn(project.worktrees.on);
      setSavedCheck(project.worktrees.check);
      setCheckText(project.worktrees.check ?? "");
    });

    if (message !== null) setFailure(message);
  })());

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

  const switchWorktrees = async (on: boolean) => {
    const previous = worktreesOn();

    setWorktreesOn(on);
    setFailure(null);
    const message = await failureOf(() => app.rpc("project.setWorktrees", { on, check: null, project: null }));

    if (message === null) return;

    setFailure(message);
    setWorktreesOn(previous);
  };

  let savingCheck = false;

  const commitCheck = async () => {
    if (savingCheck || savedCheck() === undefined) return;

    const next = checkText().trim() === "" ? null : checkText();

    if (next === savedCheck()) return;

    savingCheck = true;
    setFailure(null);
    const message = await failureOf(() => app.rpc("project.setWorktrees", { on: null, check: next, project: null }));

    savingCheck = false;

    if (message === null) return setSavedCheck(next);

    setFailure(message);
    setCheckText(savedCheck() ?? "");
  };

  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });

  const defaults = [{ value: "", label: copy.modelDefault }];

  const roleLabels = new Map([["door", copy.roleDoor], ["subagent", copy.roleSubagent]]);

  const roleLabel = (role: string) => roleLabels.get(role) ?? role;

  const chosen = (role: string) => models().find(entry => entry.role === role);

  const offerOf = (role: string) => engines().find(item => item.id === chosen(role)?.engine);

  const picker = (role: string, label: string, options: readonly { id: string; label: string }[], value: string | null | undefined, onSelect: (value: string) => void) => (
    <Show when={options.length || !chosen(role)?.engine} fallback={<span />}>
      <Combobox.Picker label={`${roleLabel(role)} ${label}`} value={value ?? ""} disabled={options.length === 0} savedLabel={copy.pickEngineFirst}
        items={options.length ? [...defaults, ...options.map(item => ({ value: item.id, label: item.label }))] : []} onSelect={onSelect} />
    </Show>
  );

  const modelRow = (role: string) => (
    <div class="settings-models-row" role="group" aria-label={roleLabel(role)}>
      <span class="settings-models-role">{roleLabel(role)}</span>
      <Combobox.Picker label={`${roleLabel(role)} ${copy.engine}`} value={chosen(role)?.engine ?? ""}
        items={[...defaults, ...engines().map(item => ({ value: item.id, label: item.label }))]}
        onSelect={engine => chooseModels(role, { engine: engine || null, model: null, effort: null })} />
      {picker(role, copy.model, offerOf(role)?.models ?? [], chosen(role)?.model, model => chooseModels(role, { model: model || null }))}
      {picker(role, copy.effort, offerOf(role)?.efforts ?? [], chosen(role)?.effort, effort => chooseModels(role, { effort: effort || null }))}
    </div>
  );

  const checkField = () => markControl("check", () => <Field.Root class="settings-field settings-check-field" disabled={worktreesOn() !== true || savedCheck() === undefined}>
          <Field.Label>{copy.checkField}</Field.Label>
          <Field.Textarea class="field-frame settings-check-input" rows={1} aria-label={copy.checkField} placeholder={copy.checkPlaceholder} value={checkText()}
            onInput={event => setCheckText(event.currentTarget.value)} onBlur={() => void commitCheck()}
            onKeyDown={event => { if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); void commitCheck(); } }} />
          <Field.HelperText>{copy.checkHint}</Field.HelperText>
        </Field.Root>);

  return <>
    <SettingsGroup name={copy.worktreesGroup}>
      <Switch description={copy.worktreesSwitchHint} showDescription checked={worktreesOn() === true} disabled={worktreesOn() === undefined} onCheckedChange={on => void switchWorktrees(on)}>{copy.worktreesSwitch}</Switch>
      {checkField()}
    </SettingsGroup>
    <Show when={roles().length}><SettingsGroup name={copy.modelsGroup}><div class="settings-models-row settings-models-head" aria-hidden="true"><span /><span>{copy.engine}</span><span>{copy.model}</span><span>{copy.effort}</span></div><For each={roles()}>{modelRow}</For></SettingsGroup></Show>
  </>;
};

/** U7887c: the Project page's content, for the Project the page is about. */
export const ProjectContent = (props: { connection: ConnectedProject | undefined }) => (
  <Show when={props.connection} keyed>{open => <ConnectedProjectContext value={open}><ProjectPage /></ConnectedProjectContext>}</Show>
);

/** U7887c: the Project page's tab and its content, offered while a Project is viewed. */
export const ProjectTab = (props: { viewed: string | null; name: string }) => (
  <Show when={props.viewed}>
    <div class="settings-category" aria-hidden="true">{copy.categoryProject(props.name)}</div>
    <Tabs.Trigger value={copy.settingsProjectPage}>{copy.settingsProject}</Tabs.Trigger>
  </Show>
);
