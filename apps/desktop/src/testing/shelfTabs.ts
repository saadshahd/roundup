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
  await waitFor(() => {
    if (!document.querySelector(".pads-tab .pads-search")) throw new Error("Pads tab has not loaded");
  });
};
