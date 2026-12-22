import { questionProbe } from "../testing/menuProbe";
import { fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, expect, vi } from "vitest";

/** Native confirmations are observed at the App seam, never as a web question. */
export const questionDialog = async () => {
  await waitFor(() => expect(questionProbe.shown).not.toBeNull());

  return questionProbe.shown!;
};

export const askToDelete = async (count: number) => {
  if (count === 1 && screen.queryByRole("button", { name: "Delete 1" }) === null) {
    const row = screen.getAllByRole("button", { pressed: true }).find(row => row.matches(".todo-row-button, .pad-name"))!;
    row.focus();
    fireEvent.keyDown(row, { key: "Backspace" });
  } else fireEvent.click(screen.getByRole("button", { name: `Delete ${count}` }));

};

export const answerQuestion = async (accepted: boolean): Promise<void> => {
  questionProbe.answer?.(accepted);
  // The answer's continuation and the writes it makes settle before the next action reads their result.
  await new Promise(resolve => setTimeout(resolve));
  flush();
};

export const confirmDeletion = async () => { await questionClosed(); };

export const questionClosed = (): Promise<void> => waitFor(() => { expect(questionProbe.shown).toBeNull(); expect(document.querySelector('[data-deletion-pending="true"]')).toBeNull(); });

beforeEach(() => { questionProbe.shown = null; questionProbe.answer = null; questionProbe.count = 0; });

/** jsdom has no layout, so Ark's focus trap finds nothing visible to focus; give every element a height for the test. Call once at the top of a test file. */
export const stubDialogLayout = (): void => {
  beforeEach(() => { vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(20); });
  afterEach(() => { vi.restoreAllMocks(); });
};
