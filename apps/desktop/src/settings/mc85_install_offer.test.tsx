import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import type { Machine } from "@contracts/machine/Machine";
import { RpcError } from "../app/seam";
import { createFakeApp } from "../testing/fakeApp";
import { useBrowserStorage } from "../state/storage";
import { AppSettings } from "./AppSettings";
import { copy } from "./copy";
import { ToastHost } from "../testing/toastHost";
import { notices } from "../testing/notices";

beforeEach(() => {
  window.localStorage.clear();
  useBrowserStorage(window.localStorage);
});

afterEach(cleanup);

const missing = () => new RpcError(-32603, "hc_missing: herdr-core is missing");

const open = async (install: () => { version: string } | Promise<{ version: string }>) => {
  const app = createFakeApp();
  let list: Machine[] = [];
  let installed = false;

  app.handlers["machine.list"] = () => ({ machines: list, version: "0.1.21" });
  app.handlers["machine.sshHosts"] = () => ["boxd.sh"];
  app.handlers["machine.install"] = async () => {
    const answer = await install();

    installed = true;

    return answer;
  };

  app.handlers["machine.add"] = ({ name }) => {
    if (!installed) throw missing();

    return (list = [...list, { name, details: {}, reachable: true }]);
  };

  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  await screen.findByLabelText("Settings", { selector: "section" });
  fireEvent.click(screen.getByText("Machines", { selector: '[role="tab"]' }));
  fireEvent.click(await screen.findByRole("button", { name: "Add a machine" }));

  const dialog = within(await screen.findByRole("dialog"));

  fireEvent.click(await dialog.findByRole("button", { name: copy.addHostLabel("boxd.sh") }));
  await dialog.findByText("herdr-core is not installed on boxd.sh");

  return { app, dialog };
};

const installs = (app: ReturnType<typeof createFakeApp>) => app.calls.filter(call => call.method === "machine.install");

it("mc85_a_missing_core_offers_the_install_with_both_steps", async () => {
  const { app, dialog } = await open(() => ({ version: "herdr-core 0.1.23" }));

  await dialog.findByText("curl -fsSL https://releases.herdr.dev/core/install.sh | sh");
  await dialog.findByText("then put herdr-core on its ssh PATH");
  await dialog.findByRole("button", { name: "Install herdr-core" });
  await dialog.findByRole("button", { name: "Cancel" });
  expect(installs(app)).toHaveLength(0);
});

it("mc85_cancel_runs_nothing_and_adds_no_machine", async () => {
  const { app, dialog } = await open(() => ({ version: "herdr-core 0.1.23" }));

  fireEvent.click(dialog.getByRole("button", { name: "Cancel" }));

  await dialog.findByRole("button", { name: copy.addHostLabel("boxd.sh") });
  expect(installs(app)).toHaveLength(0);
  expect(document.querySelectorAll(".settings-machine")).toHaveLength(1);
});

it("mc85_another_failure_kind_offers_no_install", async () => {
  const { app, dialog } = await open(() => ({ version: "herdr-core 0.1.23" }));

  app.handlers["machine.add"] = () => { throw new RpcError(-32603, "unreachable: ssh: No route"); };

  fireEvent.click(dialog.getByRole("button", { name: "Cancel" }));
  fireEvent.click(dialog.getByRole("button", { name: copy.addHostLabel("boxd.sh") }));

  await dialog.findByText(/Couldn't reach boxd.sh over ssh/);
});

it("mc86_a_double_press_runs_one_install", async () => {
  let release: () => void = () => {};

  const gate = new Promise<void>(resolve => { release = resolve; });

  const { app, dialog } = await open(async () => { await gate;

 return { version: "herdr-core 0.1.23" }; });

  const button = dialog.getByRole("button", { name: "Install herdr-core" });

  [button, button].forEach(pressed => fireEvent.click(pressed));

  await dialog.findByText("Installing herdr-core on boxd.sh…");
  release();

  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(installs(app)).toHaveLength(1);
});

it("mc86_the_install_shows_busy_text_and_no_progress_line", async () => {
  let release: () => void = () => {};

  const gate = new Promise<void>(resolve => { release = resolve; });

  const { dialog } = await open(async () => { await gate;

 return { version: "herdr-core 0.1.23" }; });

  fireEvent.click(dialog.getByRole("button", { name: "Install herdr-core" }));

  await dialog.findByText("Installing herdr-core on boxd.sh…");
  expect(dialog.getByRole("button", { name: "Install herdr-core" }).getAttribute("aria-busy")).toBe("true");
  expect(dialog.queryByRole("progressbar")).toBeNull();
  release();

  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

it("mc86_success_adds_the_machine_and_closes_the_dialog", async () => {
  let release: () => void = () => {};

  const gate = new Promise<void>(resolve => { release = resolve; });

  const { app, dialog } = await open(() => ({ version: "herdr-core 0.1.23" }));

  app.handlers["machine.list"] = () => ({ machines: [], version: "0.1.21" });
  const add = app.handlers["machine.add"];

  app.handlers["machine.add"] = async params => {
    await gate;

    return add?.(params) ?? [];
  };

  fireEvent.click(dialog.getByRole("button", { name: "Install herdr-core" }));
  await dialog.findByText("herdr-core 0.1.23");
  release();

  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const adds = app.calls.filter(call => call.method === "machine.add");

  expect(adds.at(-1)?.params).toEqual({ name: "boxd.sh" });
  const row = (await screen.findAllByRole("listitem")).find(item => item.textContent?.includes("boxd.sh"));

  expect(row?.textContent).toContain(copy.machineOnline);

  if (row === undefined) throw new Error("no boxd.sh row");

  await within(row).findByRole("button", { name: "Remove boxd.sh" });
});

it("mc87_a_failing_ssh_shows_its_last_line_as_the_cause", async () => {
  const { app, dialog } = await open(() => { throw new RpcError(-32603, "install_failed: Permission denied (publickey)."); });

  fireEvent.click(dialog.getByRole("button", { name: "Install herdr-core" }));

  await dialog.findByText("Could not install on boxd.sh: Permission denied (publickey).");
  expect(notices("alert")).toEqual([]);
  expect(app.calls.filter(call => call.method === "machine.list")).toHaveLength(1);
  await dialog.findByRole("button", { name: "Retry" });
});

it("mc87_a_step_two_failure_reads_installed_but_not_found", async () => {
  const { dialog } = await open(() => { throw new RpcError(-32603, "not_on_path: herdr-core is not on the ssh PATH"); });

  fireEvent.click(dialog.getByRole("button", { name: "Install herdr-core" }));

  await dialog.findByText("herdr-core is installed on boxd.sh but ssh cannot find it.");
  expect(dialog.queryByText(/not_on_path/)).toBeNull();
});

it("mc87_retry_runs_the_install_again_and_a_failure_adds_no_machine", async () => {
  const { app, dialog } = await open(() => { throw new RpcError(-32603, "install_failed: Connection refused"); });

  fireEvent.click(dialog.getByRole("button", { name: "Install herdr-core" }));
  fireEvent.click(await dialog.findByRole("button", { name: "Retry" }));

  await waitFor(() => expect(installs(app)).toHaveLength(2));
  await dialog.findByText("Could not install on boxd.sh: Connection refused");
  expect(notices("alert")).toEqual([]);
  expect(app.calls.filter(call => call.method === "machine.add")).toHaveLength(1);
});
