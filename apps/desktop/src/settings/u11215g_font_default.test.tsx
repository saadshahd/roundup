import { cleanup, fireEvent, render, screen, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { AppSettings } from "./AppSettings";
import { copy } from "./copy";
import { appSettings } from "./preferences";
import { createFakeApp } from "../testing/fakeApp";
import { ToastHost } from "../testing/toastHost";

afterEach(() => { cleanup(); localStorage.clear(); });

it("u11215g_the_font_family_default_names_fira_code", async () => {
  render(() => <ToastHost><AppSettings app={createFakeApp()} project={() => "/p"} /></ToastHost>);
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: "Terminal" }));
  const terminal = within(await screen.findByLabelText("Terminal", { selector: '[role="tabpanel"]' }));

  expect(appSettings().fontFamily).toBe("");
  expect(terminal.getByRole("combobox", { name: "Font family" }).textContent).toContain(copy.fontDefault);
});
