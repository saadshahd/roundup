import { createSignal } from "solid-js";
import { BusyButton } from "../ui/BusyButton";
import { copy } from "./extensionCopy";

export const SecretRow = (props: { label: string; set: boolean; save: (value: string) => Promise<void> }) => {
  const [typed, setTyped] = createSignal("");

  return <label class="extension-text"><span>{props.label}</span>
    <input class="field-frame" type="password" autocomplete="off" aria-label={props.label} value={typed()} onInput={event => setTyped(event.currentTarget.value)} />
    <span>{props.set ? copy.secretSet : copy.secretNotSet}</span>
    <BusyButton kind="quiet" busyLabel={copy.secretSaving} onClick={() => props.save(typed()).then(() => setTyped(""))}>{copy.secretSave}</BusyButton>
  </label>;
};
