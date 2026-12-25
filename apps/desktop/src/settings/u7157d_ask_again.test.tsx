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

it("u7157d_ask_again_brings_back_one_question_and_the_last_one_removes_the_group", async () => {
  const ask = vi.fn(async () => ({ accepted: true, suppressed: true }));

  await askOnce({ ask }, "close-terminal", question);
  await askOnce({ ask }, "close-project", question);
  render(() => <ToastHost><AppSettings app={createFakeApp()} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  await screen.findByLabelText("Settings", { selector: "section" });
  fireEvent.click(screen.getByText("Alerts", { selector: '[role="tab"]' }));
  const name = (key: "close-terminal" | "close-project") => copy.askAgainName(copy.askAgainActions[key]);

  const search = screen.getByPlaceholderText(copy.settingsSearch);
  fireEvent.input(search, { target: { value: "still running" } });
  await waitFor(() => expect(screen.getByText(`${copy.settingsAlerts} › ${copy.askAgainHeading}`)).toBeTruthy());
  fireEvent.input(search, { target: { value: "" } });

  fireEvent.click(await screen.findByRole("button", { name: name("close-terminal") }));
  await waitFor(() => expect(isSuppressed("close-terminal")).toBe(false));
  expect(isSuppressed("close-project")).toBe(true);
  await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("button", { name: name("close-project") })));

  fireEvent.click(screen.getByRole("button", { name: name("close-project") }));
  await waitFor(() => expect(screen.queryByRole("group", { name: copy.askAgainHeading })).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("tab", { name: "Alerts" })));
});
