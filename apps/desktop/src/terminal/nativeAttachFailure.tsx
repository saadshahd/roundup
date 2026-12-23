import { render } from "@solidjs/web";
import { saveAppSettings } from "../settings/preferences";
import { BusyButton } from "../ui/BusyButton";
import { copy as sharedCopy } from "../sharedCopy";
import { copy } from "./copy";

export const showAttachFailure = (host: HTMLElement, retryAttach: () => void): void => {
  const mount = document.createElement("div");
  let dispose = (): void => {};

  const leave = (): void => {
    dispose();
    mount.remove();
  };

  const standard = (): Promise<string | null> => {
    leave();

    return saveAppSettings({ gpuTerminal: false });
  };

  mount.className = "gpu-terminal-failed-mount";
  host.append(mount);
  dispose = render(() => (
    <div class="gpu-terminal-failed" role="alert">
      <p>{copy.gpuTerminalFailed}</p>
      <div class="gpu-terminal-failed-actions">
        <button type="button" data-button="primary" onClick={() => { leave(); retryAttach(); }}>{copy.retryGpuTerminal}</button>
        <BusyButton kind="quiet" busyLabel={sharedCopy.saving} onClick={standard}>{copy.useStandardTerminal}</BusyButton>
      </div>
    </div>
  ), mount);
};
