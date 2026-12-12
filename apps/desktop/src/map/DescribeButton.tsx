import { createMemo, createSignal, Show } from "solid-js";
import type { useConnectedProject } from "../state/connectedProject";
import { failureOf } from "../app/failureOf";
import { DialogFailure } from "../ink/MountedLine";
import { BusyButton } from "../ui/BusyButton";
import { Dialog } from "../ui/Dialog";
import { copy } from "./copy";
import { bareDirsOf, type Tile } from "./tree";
import { describeName, describePrompt } from "./describe";

/** PM4a, PM4b: the map header's button and the prompt sheet; Start Agent is the only place the map spends model usage (P9). */
const Sheet = (props: { app: ReturnType<typeof useConnectedProject>["app"]; cwd: string; project: string; folders: readonly string[] }) => {
  const [open, setOpen] = createSignal(false);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [busy, setBusy] = createSignal(false);
  let actions: HTMLDivElement | undefined;
  const prompt = () => describePrompt(props.project, props.folders);

  const start = async () => {
    const { app, cwd } = props;
    const text = prompt();

    setBusy(true);
    const failed = await failureOf(async () => { await app.rpc("agent.spawn", { cwd, prompt: text, parent: null, name: describeName, appNamed: true }); });

    setBusy(false);
    setFailure(failed);

    if (failed === null) setOpen(false);
  };

  return <>
    <button type="button" class="map-describe" data-button="quiet" onClick={() => { setFailure(null); setOpen(true); }}>{copy.describe(props.folders.length)}</button>
    <Dialog.Root open={open()} initialFocusEl={() => actions?.querySelector<HTMLElement>("button[data-busy-button]")} onOpenChange={details => setOpen(details.open)}>
      <Dialog.Content class="app-dialog-form">
        <Dialog.Title>{copy.describeTitle}</Dialog.Title>
        <pre class="map-describe-prompt" tabindex="0" aria-label={copy.describePrompt}>{prompt()}</pre>
        <DialogFailure message={failure()} dismiss={() => setFailure(null)} />
        <div class="app-dialog-actions" ref={actions}>
          <Dialog.CloseTrigger type="button" data-button="quiet">{copy.cancel}</Dialog.CloseTrigger>
          <BusyButton kind="primary" busy={busy()} busyLabel={copy.starting} onClick={start}>{copy.startAgent}</BusyButton>
        </div>
      </Dialog.Content>
    </Dialog.Root>
  </>;
};

/** The header's button for the bare folders of the level in view, absent when there are none. */
export const Describe = (props: { app: ReturnType<typeof useConnectedProject>["app"]; cwd: string; project: string; tiles: () => Tile[] }) => {
  const bare = createMemo(() => bareDirsOf(props.tiles()));

  return <Show when={bare().length > 0}><Sheet app={props.app} cwd={props.cwd} project={props.project} folders={bare()} /></Show>;
};
