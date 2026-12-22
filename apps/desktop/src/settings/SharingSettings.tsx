import { createSignal, Show } from "solid-js";
import type { App } from "../app/seam";
import { BusyButton } from "../ui/BusyButton";
import { Field } from "../ui/Field";
import { copy } from "./copy";
import { createSavedSetting } from "./savedSetting";

/** SH12: the relay a shared Workstream's address uses; empty means Tailscale's free relays. */
export const SharingSettings = (props: { app: App; project: () => string | null }) => {
  const calls = () => props.app.forProject(props.project() ?? "");
  const [typed, setTyped] = createSignal<string | null>(null);
  // oxlint-disable-next-line solid/reactivity -- the helper reads inside its tracked async signal
  const saved = createSavedSetting(async () => (await calls().rpc("share.relay", null)).relay, { retry: false });

  const save = () => {
    const relay = (typed() ?? saved.value() ?? "").trim();

    const client = calls();

    return saved.save(relay, async () => { await client.rpc("share.setRelay", { relay }); }, () => setTyped(null));
  };

  return <Show when={saved.value() !== null}>
    <Field.Root class="settings-field">
      <Field.Label>{copy.sharingRelay}</Field.Label>
      <Field.Input value={typed() ?? saved.value() ?? ""} placeholder={copy.sharingRelayPlaceholder} spellcheck={false} autocorrect="off" autocapitalize="off" onValueChange={value => setTyped(value)} />
      <Field.HelperText>{copy.sharingRelayHint}</Field.HelperText>
      <BusyButton kind="quiet" class="word" busyLabel={copy.saving} busy={saved.saving()} onClick={() => void save()}>{copy.save}</BusyButton>
    </Field.Root>
  </Show>;
};
