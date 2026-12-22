import { Show } from "solid-js";
import { Switch } from "../ui/Switch";
import { BusyButton } from "../ui/BusyButton";
import { StateMark } from "../ink/StateMark";
import type { UpdateProgress } from "../app/seam";
import type { Program, Updates } from "../state/updates";
import { copy } from "./copy";
import { kindOf } from "./machineFailure";

const shown = {
  roundup: {
    name: copy.roundup,
    button: copy.updateRoundup,
    keeps: copy.settingsAgents,
  },
  core: {
    name: copy.herdrCore,
    button: copy.updateCore,
    keeps: copy.updateKeepsTerminals,
  },
} as const;

const roundupFailures = new Map<string, string>(Object.entries(copy.updateFailures));

export const updateFailure = (updates: Updates, program: Program) => {
  const message = updates.failure(program);

  if (message === null || program === "core") return message;

  return roundupFailures.get(kindOf(message)) ?? copy.updateFailed;
};

export const progressLine = (now: UpdateProgress | null) => now === null ? null : now.stage === "installing" ? copy.updateInstalling : copy.updateDownloading(now.downloaded, now.total);

export const UpdateRow = (props: { program: Program; updates: Updates }) => {
  const own = () => shown[props.program];

  const row = () => props.updates.facts()?.[props.program] ?? null;

  const caption = () => {
    const facts = row();

    return facts ? copy.updateName(own().name, facts.version) : own().name;
  };

  const progress = () => progressLine(props.program === "roundup" && props.updates.picked() === null ? props.updates.progress() : null);

  const state = () => {
    const ready = row()?.ready;

    if (ready) return copy.updateReady(ready, own().keeps);

    return row() ? copy.upToDate : copy.updateNotFound;
  };

  return (
    <div
      class="settings-field settings-update"
      role="group"
      aria-label={own().name}
    >
      <span class="settings-field-caption">{caption()}</span>
      <span class="settings-hint">{state()}</span>
      <Show when={row()?.ready}>
        <BusyButton
          class="settings-update-button"
          kind="quiet"
          busyLabel={copy.updating}
          busy={props.updates.running(props.program)}
          disabled={props.updates.picked() !== null}
          onClick={() => props.updates.update(props.program)}
        >
          {own().button}
        </BusyButton>
      </Show>
      <StateMark text={progress()} busy={props.updates.running(props.program)} />
    </div>
  );
};

export const LookForUpdates = (props: { updates: Updates; onChange: (looking: boolean) => void }) => (
  <Switch
    showDescription
    description={props.updates.looking() ? copy.lookForUpdatesHint : copy.updatesOff}
    checked={props.updates.looking()}
    onCheckedChange={props.onChange}
  >{copy.lookForUpdates}</Switch>
);
