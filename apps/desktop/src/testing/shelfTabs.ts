import { captureActions } from "../keys/registry";
import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";

export const showShelfTab = (name: "Todos" | "Pads"): void => {
  if (!screen.queryByLabelText("Bench", { selector: '[role="tablist"]' })) {
    captureActions(document.activeElement).find(action => action.value === "action:leader:B")?.run();
    flush();
  }

  const tab = within(screen.getByLabelText("Bench", { selector: '[role="tablist"]' })).getByRole("tab", { name: new RegExp(`^${name}`) });

  if (tab.getAttribute("aria-expanded") !== "true") {
    fireEvent.click(tab);
    flush();
  }
};

export const showPadsSearch = async (): Promise<void> => {
  const count = await waitFor(() => {
    const line = document.querySelector<HTMLElement>(".pads-tab .pads-count-line");

    if (!line) throw new Error("Pads tab has not loaded");

    return line;
  });

  if (count.getAttribute("aria-expanded") === "false") {
    fireEvent.click(count);
    flush();
  }
};
