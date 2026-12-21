import { createSignal, refresh, Show } from "solid-js";
import { plainFailure } from "../app/refusalCopy";
import { createMessageToast } from "../ink/messageToast";
import type { App } from "../app/seam";
import { Switch } from "../ui/Switch";
import { copy } from "./copy";

/** AF21: whether Agents report on their own; the Daemon holds it for every Project, off until the user turns it on. */
export const ReportingSettings = (props: { app: App }) => {
  const calls = () => props.app.forProject("");
  const [failure, setFailure] = createSignal<string | null>(null);
  const [saving, setSaving] = createSignal(false);

  const [settings, setSettings] = createSignal(async () => {
    try { return await calls().rpc("daemon.getReporting", null); }
    catch (error) { if (!(error instanceof Error)) throw error; setFailure(plainFailure(error));

 return null; }
  }, { loadingValue: null });

  createMessageToast({
    started: true,
    get message() { return failure(); },
    dismiss: () => setFailure(null),
    get recover() { return settings() ? undefined : { run: () => refresh(settings), label: copy.storageRetry }; },
  });

  const save = async (automaticReports: boolean) => {
    if (saving()) return;
    setSaving(true);

    try {
      await calls().rpc("daemon.setReporting", { automaticReports });
      setSettings({ automaticReports });
      setFailure(null);
    } catch (error) {
      if (!(error instanceof Error)) throw error;
      setFailure(plainFailure(error));
    } finally { setSaving(false); }
  };

  return <Show when={settings()}>{value => (
    <Switch checked={value().automaticReports} disabled={saving()} description={copy.automaticReportsHint} showDescription
      onCheckedChange={checked => void save(checked)}>{copy.automaticReports}</Switch>
  )}</Show>;
};
