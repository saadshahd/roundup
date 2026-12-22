import { Show } from "solid-js";
import type { App } from "../app/seam";
import { Switch } from "../ui/Switch";
import { copy } from "./copy";
import { createSavedSetting } from "./savedSetting";

export const ReportingSettings = (props: { app: App }) => {
  const calls = () => props.app.forProject("");
  // oxlint-disable-next-line solid/reactivity -- the helper reads inside its tracked async signal
  const settings = createSavedSetting(() => calls().rpc("daemon.getReporting", null), { retry: true });

  const save = (automaticReports: boolean) => {
    const client = calls();

    return settings.save({ automaticReports }, async () => { await client.rpc("daemon.setReporting", { automaticReports }); });
  };

  return <Show when={settings.value()}>{value => (
    <Switch checked={value().automaticReports} disabled={settings.saving()} description={copy.automaticReportsHint} showDescription
      onCheckedChange={checked => void save(checked)}>{copy.automaticReports}</Switch>
  )}</Show>;
};
