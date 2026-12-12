import { createSignal, Show } from "solid-js";
import { plainFailure } from "../app/refusalCopy";
import type { App } from "../app/seam";
import { createMessageToast } from "../ink/messageToast";
import { BusyButton } from "../ui/BusyButton";
import { Field } from "../ui/Field";
import { copy } from "./copy";

/** SH12: the relay a shared Workstream's address uses; empty means Tailscale's free relays. */
export const SharingSettings = (props: { app: App; project: () => string | null }) => {
  const calls = () => props.app.forProject(props.project() ?? "");
  const [failure, setFailure] = createSignal<string | null>(null);
  const [saving, setSaving] = createSignal(false);
  const [typed, setTyped] = createSignal<string | null>(null);

  const [saved, setSaved] = createSignal(async () => {
    try { return (await calls().rpc("share.relay", null)).relay; }
    catch (error) { if (!(error instanceof Error)) throw error; setFailure(plainFailure(error));

      return null; }
  }, { loadingValue: null });

  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });

  const save = async () => {
    const relay = (typed() ?? saved() ?? "").trim();

    if (saving()) return;

    setSaving(true);

    try {
      await calls().rpc("share.setRelay", { relay });
      setSaved(relay);
      setTyped(null);
      setFailure(null);
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      setFailure(plainFailure(error));
    } finally { setSaving(false); }
  };

  return <Show when={saved() !== null}>
    <Field.Root class="settings-field">
      <Field.Label>{copy.sharingRelay}</Field.Label>
      <Field.Input value={typed() ?? saved() ?? ""} placeholder={copy.sharingRelayPlaceholder} spellcheck={false} autocorrect="off" autocapitalize="off" onValueChange={value => setTyped(value)} />
      <Field.HelperText>{copy.sharingRelayHint}</Field.HelperText>
      <BusyButton kind="quiet" class="word" busyLabel={copy.saving} busy={saving()} onClick={() => void save()}>{copy.save}</BusyButton>
    </Field.Root>
  </Show>;
};
