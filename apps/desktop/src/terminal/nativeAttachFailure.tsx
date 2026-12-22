import { render } from "@solidjs/web";
import { saveAppSettings } from "../settings/preferences";
import { copy } from "./copy";

export const showAttachFailure = (host: HTMLElement, retryAttach: () => void): void => {
  const mount = document.createElement("div");
  let dispose = (): void => {};

  const leave = (): void => {
    dispose();
    mount.remove();
  };

  mount.className = "gpu-terminal-failed-mount";
  host.append(mount);
  dispose = render(() => (
    <div class="gpu-terminal-failed" role="alert">
      <p>{copy.gpuTerminalFailed}</p>
      <div class="gpu-terminal-failed-actions">
        <button type="button" data-button="primary" onClick={() => { leave(); retryAttach(); }}>{copy.retryGpuTerminal}</button>
        <button type="button" data-button="quiet" onClick={() => { leave(); void saveAppSettings({ gpuTerminal: false }); }}>{copy.useStandardTerminal}</button>
      </div>
    </div>
  ), mount);
};
