import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import type { Machine } from "@contracts/machine/Machine";
import { createFakeApp } from "../testing/fakeApp";
import { useBrowserStorage } from "../state/storage";
import { AppSettings } from "./AppSettings";
import { ToastHost } from "../testing/toastHost";

beforeEach(() => {
  window.localStorage.clear();
  useBrowserStorage(window.localStorage);
});

afterEach(cleanup);

const old: Machine = { name: "old", details: {}, reachable: true, outdated: true };

const open = async (app: ReturnType<typeof createFakeApp>) => {
  app.handlers["machine.list"] = () => ({ machines: [old], version: "0.1.21" });
  app.handlers["machine.sshHosts"] = () => [];
  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  await screen.findByLabelText("Settings", { selector: "section" });
  fireEvent.click(screen.getByText("Machines", { selector: '[role="tab"]' }));

  return await screen.findByRole("list", { name: "Machines" });
};

const isIconOnly = (button: HTMLElement) => button.querySelector("svg") !== null && !Array.from(button.childNodes).some(node => node.nodeType === Node.TEXT_NODE && node.textContent?.trim());

it("u11216a_row_actions_are_icon_buttons_named_by_their_word", async () => {
  const list = await open(createFakeApp());

  for (const name of ["Update old", "Remove old"]) {
    const button = await within(list).findByRole("button", { name });

    expect(isIconOnly(button)).toBe(true);
  }

  for (const name of ["Add a machine", "← Back"]) expect(isIconOnly(await screen.findByRole("button", { name }))).toBe(true);

  const add = screen.getByRole("button", { name: "Add a machine" });

  fireEvent.pointerEnter(add, { pointerType: "mouse" });
  expect((await screen.findByRole("tooltip")).textContent).toBe(add.getAttribute("aria-label"));
});

it("u11216b_dialog_buttons_and_save_stay_words", async () => {
  await open(createFakeApp());
  fireEvent.click(await screen.findByRole("button", { name: "Add a machine" }));
  const dialog = await screen.findByRole("dialog");

  for (const name of ["Close", "Add machine"]) expect(within(dialog).getByRole("button", { name }).textContent).toBe(name);
});

it("u11216c_a_busy_icon_button_keeps_its_box_and_is_disabled", async () => {
  const app = createFakeApp();
  const { promise, resolve } = Promise.withResolvers<Machine[]>();
  const list = await open(app);

  app.handlers["machine.update"] = () => promise;
  const button = await within(list).findByRole("button", { name: "Update old" });

  fireEvent.click(button);
  await waitFor(() => expect(button.getAttribute("aria-busy")).toBe("true"));
  expect(button.getAttribute("aria-disabled") === "true" || button.hasAttribute("disabled")).toBe(true);
  expect(isIconOnly(button)).toBe(true);
  expect(button.textContent?.trim()).toBe("");
  resolve([{ ...old, outdated: false }]);
});
