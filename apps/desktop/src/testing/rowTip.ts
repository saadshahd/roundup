import { waitFor } from "@solidjs/testing-library";
import { copy } from "./copy";

export const rowStatusLabel = async (row: HTMLElement): Promise<string> => {
  let label = "";

  await waitFor(() => {
    label = (row.getAttribute("aria-label") ?? "").split(copy.comma)[1] ?? "";

    if (label === "") throw new Error("the row's accessible name has no Status label");
  });

  return label;
};

export const shownText = (node: Node): string =>
  node instanceof Element && node.matches("[data-slot=tooltip-content]") ? ""
    : node.nodeType === Node.TEXT_NODE ? node.textContent ?? ""
      : [...node.childNodes].map(shownText).join("");
