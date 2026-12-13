import userEvent from "@testing-library/user-event";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { AppSettings } from "./AppSettings";
import { appSettings } from "./preferences";
import { createFakeApp } from "../testing/fakeApp";
import { openPad, openShelf, padOf } from "../pads/padsFixture";
import { USER } from "../testing/nodes";
import { useBrowserStorage } from "../state/storage";
import { ToastHost } from "../testing/toastHost";

const settings = async () => {
  render(() => <ToastHost><AppSettings app={createFakeApp()} project={() => null} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: "Pads" }));

  return screen.findByRole("radiogroup", { name: "Default width" });
};

const choose = async (choice: string) => {
  const group = await settings();

  if (choice === "Wide") {
    fireEvent.click(within(group).getByRole("radio", { name: "Narrow" }));
    await waitFor(() => expect(appSettings().padWidth).toBe("narrow"));
  }

  fireEvent.click(within(group).getByRole("radio", { name: choice }));
  await waitFor(() => expect(appSettings().padWidth).toBe(choice.toLowerCase()));
  fireEvent.click(screen.getByRole("button", { name: "← Back" }));
};

const selected = async (choice: string) => {
  const group = await screen.findByRole("radiogroup", { name: "Width" });
  await waitFor(() => expect(within(group).getByRole("radio", { name: choice }).getAttribute("aria-checked")).toBe("true"));
};

afterEach(() => { cleanup(); localStorage.clear(); });

it.each(["Narrow", "Wide", "Full"].flatMap(choice => ["close", "switch"].map(path => [choice, path])))("u5560b_saved_default_initialises_each_pad_opening %s %s", async (choice, path) => {
  await choose(choice);
  const { connected } = await openShelf([padOf("one", USER, "text"), padOf("two", USER, "other")]);
  const editor = await openPad("one");
  await selected(choice);
  const local = choice === "Full" ? "Wide" : "Full";
  fireEvent.click(screen.getByRole("radio", { name: local }));
  await selected(local);

  if (path !== "switch") {
    connected.padCentre.close();
    await waitFor(() => expect(editor.isConnected).toBe(false));
  }

  await openPad(path === "close" ? "one" : "two");

  await selected(choice);
});

it.each(["narrow", "invalid", null])("u5560b_default_survives_restart_and_defaults_alone %s", async stored => {
  await choose("Narrow");
  cleanup();
  const record = JSON.parse(localStorage.getItem("roundup:app-settings")!);
  record.fontSize = 19;

  if (stored === null) delete record.padWidth;
  else record.padWidth = stored;
  localStorage.setItem("roundup:app-settings", JSON.stringify(record));
  useBrowserStorage(localStorage);
  const group = await settings();
  const expected = stored === "narrow" ? "Narrow" : "Wide";
  expect(within(group).getByRole("radio", { name: expected }).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(screen.getByRole("tab", { name: "Terminal" }));
  expect(await screen.findByRole("spinbutton", { name: "Font size" })).toHaveProperty("value", "19");
  fireEvent.click(screen.getByRole("button", { name: "← Back" }));
  await openShelf([padOf("note", USER, "text")]);
  await openPad("note");
  await selected(expected);
});
