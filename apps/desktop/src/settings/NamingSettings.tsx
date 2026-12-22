import { Show } from "solid-js";
import { BusyButton } from "../ui/BusyButton";
import * as v from "valibot";
import type { App } from "../app/seam";
import { copy } from "./copy";
import { draftStorage } from "../state/storage";
import { Field } from "../ui/Field";
import { Switch } from "../ui/Switch";
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";
import { createSavedSetting } from "./savedSetting";

/** Global naming preferences use the existing RPC seam even before a Project is open. */
export const NamingSettings = (props: { app: App }) => {
  const calls = props.app.forProject("");
  const drafts = draftStorage("naming-settings");
  const draftLine = dismissable(() => drafts.problem() ? copy.draftRetention(copy.settings, copy.namingGuide, drafts.problem()!.cause) : null);
  drafts.validate("settings", v.object({ text: v.string() }));
  const destination = { surface: "settings", object: "namingGuide", recipient: null };
  const draft = () => drafts.list().findLast(item => item.destination.object === "namingGuide");
  const settings = createSavedSetting(() => calls.rpc("daemon.getNaming", null), { retry: true });

  createMessageToast({
    started: true,
    get message() { return draftLine.message(); },
    dismiss: draftLine.dismiss,
    recover: { run: () => drafts.retry(), label: copy.storageRetry },
  });

  const text = () => String(draft()?.value.text ?? settings.value()?.namingGuide ?? "");

  const save = (automaticRenaming: boolean, guide: string, revision?: string) => {
    if (!guide.trim()) { settings.refuse(copy.namingGuideRefusal);

      return Promise.resolve(); }

    const next = { automaticRenaming, namingGuide: guide };

    return settings.save(next, async () => { await calls.rpc("daemon.setNaming", next); }, () => { if (revision) drafts.discard(revision); });
  };

  return <>
    <Show when={settings.value()}>{value => <>
      <Switch checked={value().automaticRenaming} disabled={settings.saving()} description={copy.automaticRenamingHint}
        onCheckedChange={checked => void save(checked, value().namingGuide)}>{copy.automaticRenaming}</Switch>
      <Field.Root class="settings-field settings-naming">
        <Field.Label>{copy.namingGuide}</Field.Label>
        <Field.Textarea rows={4} spellcheck="false" autocorrect="off" autocapitalize="off" defaultValue={text()} onInput={event => {
          const input = event.currentTarget;
          drafts.edit(destination, { text: input.value }, { start: input.selectionStart, end: input.selectionEnd, direction: input.selectionDirection }, "ordinary");
        }} />
        <Field.HelperText>{copy.namingGuideHint}</Field.HelperText>
        <BusyButton kind="quiet" class="word" busyLabel={copy.saving} busy={settings.saving()} onClick={() => save(value().automaticRenaming, text(), draft()?.revision)}>{copy.save}</BusyButton>
      </Field.Root>
    </>}</Show>
  </>;
};
