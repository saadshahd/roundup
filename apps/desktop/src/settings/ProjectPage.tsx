import { Show, createSignal, onSettled } from "solid-js";
import { copy } from "./copy";
import { createMessageToast } from "../ink/messageToast";
import { SettingsGroup } from "./SettingsShell";
import { ConnectedProjectContext, useConnectedProject, type ConnectedProject } from "../state/connectedProject";
import { failureOf } from "../app/failureOf";
import { markControl } from "./place";
import { Tabs } from "../ui/Tabs";
import { Field } from "../ui/Field";
import { Switch } from "../ui/Switch";

/** U7887a: the Project page of Settings, for the connection it sits in: Worktrees. */
export const ProjectPage = () => {
  const { app } = useConnectedProject();
  const [failure, setFailure] = createSignal<string | null>(null);

  const [worktreesOn, setWorktreesOn] = createSignal<boolean | undefined>(undefined);
  const [savedCheck, setSavedCheck] = createSignal<string | null | undefined>(undefined);
  const [checkText, setCheckText] = createSignal("");

  // Each opening reads the current Worktrees check.
  onSettled(() => void (async () => {
    const message = await failureOf(async () => {
      const project = await app.rpc("project.get", null);
      setWorktreesOn(project.worktrees.on);
      setSavedCheck(project.worktrees.check);
      setCheckText(project.worktrees.check ?? "");
    });

    if (message !== null) setFailure(message);
  })());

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

  const checkField = () => markControl("check", () => <Field.Root class="settings-field settings-check-field" disabled={worktreesOn() !== true || savedCheck() === undefined}>
          <Field.Label>{copy.checkField}</Field.Label>
          <Field.Textarea class="field-frame settings-check-input" rows={1} aria-label={copy.checkField} placeholder={copy.checkPlaceholder} value={checkText()}
            onValueChange={setCheckText} onBlur={() => void commitCheck()}
            onKeyDown={event => { if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); void commitCheck(); } }} />
          <Field.HelperText>{copy.checkHint}</Field.HelperText>
        </Field.Root>);

  return <>
    <SettingsGroup name={copy.worktreesGroup}>
      <Switch description={copy.worktreesSwitchHint} showDescription checked={worktreesOn() === true} disabled={worktreesOn() === undefined} onCheckedChange={on => void switchWorktrees(on)}>{copy.worktreesSwitch}</Switch>
      {checkField()}
    </SettingsGroup>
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
