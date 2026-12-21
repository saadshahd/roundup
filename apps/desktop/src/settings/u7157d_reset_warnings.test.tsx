import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createFakeApp } from "../testing/fakeApp";
import { AppSettings } from "./AppSettings";
import { useBrowserStorage } from "../state/storage";
import { askOnce, isSuppressed } from "./warnings";
import { ToastHost } from "../testing/toastHost";
import { copy } from "./copy";

beforeEach(() => { window.localStorage.clear(); useBrowserStorage(window.localStorage); });

afterEach(cleanup);

const question = { title: "Close?", message: "m", okLabel: "Close", cancelLabel: "Keep" };

const stub = (...answers: Array<boolean | { accepted: boolean; suppressed: boolean }>) => {
  const ask = vi.fn(async () => answers.shift() ?? true);

  return { app: { ask }, ask };
};

it("u7157d_reset_warnings_asks_every_question_again", async () => {
  const { app, ask } = stub({ accepted: true, suppressed: true });

  await askOnce(app, "close-terminal", question);
  render(() => <ToastHost><AppSettings app={createFakeApp()} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  await screen.findByLabelText("Settings", { selector: "section" });
  fireEvent.click(screen.getByText("Alerts", { selector: '[role="tab"]' }));
  const button = await screen.findByRole("button", { name: "Reset warnings" });

  expect(button.getAttribute("aria-disabled")).not.toBe("true");
  expect(screen.getByText(copy.skippedCount(1))).toBeTruthy();
  fireEvent.click(button);
  await waitFor(() => expect(isSuppressed("close-terminal")).toBe(false));
  expect(await screen.findByText(copy.skippedCount(0))).toBeTruthy();
  await askOnce(app, "close-terminal", question);
  expect(ask).toHaveBeenCalledTimes(2);
  expect(button.getAttribute("aria-disabled")).toBe("true");
});
