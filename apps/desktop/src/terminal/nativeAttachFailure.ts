import { saveAppSettings } from "../settings/preferences";
import { copy } from "./copy";

export const showAttachFailure = (host: HTMLElement, retryAttach: () => void): void => {
  const notice = document.createElement("div");
  const message = document.createElement("p");
  const retry = document.createElement("button");
  const standard = document.createElement("button");

  notice.className = "gpu-terminal-failed";
  notice.setAttribute("role", "alert");
  message.textContent = copy.gpuTerminalFailed;
  retry.type = standard.type = "button";
  retry.textContent = copy.retryGpuTerminal;
  standard.textContent = copy.useStandardTerminal;
  retry.addEventListener("click", () => {
    notice.remove();
    retryAttach();
  });
  standard.addEventListener("click", () => {
    notice.remove();
    void saveAppSettings({ gpuTerminal: false });
  });
  notice.append(message, retry, standard);
  host.replaceChildren(notice);
};
