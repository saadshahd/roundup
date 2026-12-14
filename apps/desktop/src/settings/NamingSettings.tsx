import { plainFailure } from "../app/refusalCopy";
import { createSignal, refresh, Show } from "solid-js";
import { BusyButton } from "../ui/BusyButton";
import * as v from "valibot";
import type { App } from "../app/seam";
import { copy } from "./copy";
import { draftStorage } from "../state/storage";
import { Field } from "../ui/Field";
import { Switch } from "../ui/Switch";
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";

/** Global naming preferences use the existing RPC seam even before a Project is open. */
export const NamingSettings = (props: { app: App }) => {
  const calls = props.app.forProject("");
  const drafts = draftStorage("naming-settings");
  const draftLine = dismissable(() => drafts.problem() ? copy.draftRetention(copy.settings, copy.namingGuide, drafts.problem()!.cause) : null);
  drafts.validate("settings", v.object({ text: v.string() }));
  const destination = { surface: "settings", object: "namingGuide", recipient: null };
  const draft = () => drafts.list().findLast(item => item.destination.object === "namingGuide");
  const [failure, setFailure] = createSignal<string | null>(null);
  const [saving, setSaving] = createSignal(false);

  const [settings, setSettings] = createSignal(async () => {
    try { return await calls.rpc("daemon.getNaming", null); }
    catch (error) { if (!(error instanceof Error)) throw error; setFailure(plainFailure(error));

 return null; }
  }, { loadingValue: null });

  createMessageToast({
    started: true,
    get message() { return failure(); },
    dismiss: () => setFailure(null),
    get recover() { return settings() ? undefined : { run: () => refresh(settings), label: copy.storageRetry }; },
  });

  createMessageToast({
    started: true,
    get message() { return draftLine.message(); },
    dismiss: draftLine.dismiss,
    recover: { run: () => drafts.retry(), label: copy.storageRetry },
  });

  const text = () => String(draft()?.value.text ?? settings()?.namingGuide ?? "");

  const save = async (automaticRenaming: boolean, guide: string, revision?: string) => {
    if (!guide.trim()) { setFailure(copy.namingGuideRefusal);

 return; }

    if (saving()) return;
    setSaving(true);

    try {
      await calls.rpc("daemon.setNaming", { automaticRenaming, namingGuide: guide });
      setSettings({ automaticRenaming, namingGuide: guide });

      if (revision) drafts.discard(revision);
      setFailure(null);
    } catch (error) {
      if (!(error instanceof Error)) throw error;
      setFailure(plainFailure(error));
    } finally { setSaving(false); }
  };

  return <>
    <Show when={settings()}>{value => <>
      <Switch checked={value().automaticRenaming} disabled={saving()} description={copy.automaticRenamingHint}
        onCheckedChange={checked => void save(checked, value().namingGuide)}>{copy.automaticRenaming}</Switch>
      <Field.Root class="settings-field settings-naming">
        <Field.Label>{copy.namingGuide}</Field.Label>
        <Field.Textarea rows={4} spellcheck="false" autocorrect="off" autocapitalize="off" defaultValue={text()} onInput={event => {
          const input = event.currentTarget;
          drafts.edit(destination, { text: input.value }, { start: input.selectionStart, end: input.selectionEnd, direction: input.selectionDirection }, "ordinary");
        }} />
        <Field.HelperText>{copy.namingGuideHint}</Field.HelperText>
        <BusyButton kind="quiet" class="word" busyLabel={copy.saving} busy={saving()} onClick={() => save(value().automaticRenaming, text(), draft()?.revision)}>{copy.save}</BusyButton>
      </Field.Root>
    </>}</Show>
  </>;
};
