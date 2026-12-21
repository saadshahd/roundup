import { For } from "solid-js";
import { Switch } from "../ui/Switch";
import { copy, stateLabel } from "./copy";
import { alertChoices, alertStates, appSettings } from "./preferences";
import type { saveAppSettings } from "./preferences";

/** U5232, U11215f: one header row names the three choices; each state row holds three Switches that save their own choice. */
export const AlertSettings = (props: { save: (patch: Parameters<typeof saveAppSettings>[0]) => void }) => <>
  <div class="settings-alert-row settings-alert-head" aria-hidden="true">
    <span>{copy.choiceLabels.alert}</span><span>{copy.choiceLabels.sound}</span><span>{copy.choiceLabels.badge}</span>
  </div>
  <For each={alertStates}>{state => <div class="settings-alert-row" role="group" aria-label={stateLabel(state)}>
    <span class="settings-alert-state" aria-hidden="true">{stateLabel(state)}</span>
    <For each={alertChoices}>{choice => <Switch checked={appSettings().stateAlerts[state][choice]}
      onCheckedChange={checked => props.save({ stateAlerts: { ...appSettings().stateAlerts, [state]: { ...appSettings().stateAlerts[state], [choice]: checked } } })}><span class="settings-visually-hidden">{`${stateLabel(state)} ${copy.choiceLabels[choice]}`}</span></Switch>}</For>
  </div>}</For>
</>;
