import { copy as windowCopy } from "../window/copy";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { createFakeApp } from "../testing/fakeApp";
import { RequestedApp } from "../testing/requestedApp";
import { seedApp } from "../testing/seeds";
import { RpcError } from "./seam";

afterEach(cleanup);

it("u4464_a_recent_folder_opens_that_project_u52_caps_the_list_at_five", async () => {
  const { app } = seedApp("first-run-five", 0);
  app.recentProjects = async () => ["/repos/payments-api", "/repos/two", "/repos/three", "/repos/four", "/repos/five", "/repos/six"];
  const open = vi.spyOn(app, "openProject");
  render(() => <RequestedApp app={app} reducedMotion={() => true} clock={() => 0} />);
  const recent = (await screen.findByRole("button", { name: "/repos/payments-api" })).closest("ul");

  if (!recent) throw new Error("The recent folders are not in a list");
  expect(within(recent).getAllByRole("button")).toHaveLength(5);
  fireEvent.click(await screen.findByRole("button", { name: "/repos/payments-api" }));
  await waitFor(() => expect(open.mock.calls).toEqual([["/repos/payments-api"]]));
});

it("u52_missing_binary_and_failed_recent_open_keep_both_failures_visible", async () => {
  const app = createFakeApp();
  app.recentProjects = async () => ["/repos/one"];
  app.claudeBinary = async () => null;
  const failure = new RpcError(-32603, "Folder unavailable; choose another folder");
  app.opened.failure = failure;
  render(() => <RequestedApp app={app} reducedMotion={() => true} clock={() => 0} />);
  await screen.findByText(windowCopy.claudeFix);
  fireEvent.click(await screen.findByRole("button", { name: "/repos/one" }));
  expect(await screen.findByText(failure.message, { selector: ".ink" })).toBeTruthy();
  expect(screen.getByText(windowCopy.claudeFix)).toBeTruthy();
});

it("u52_empty_recents_omit_the_list_and_show_the_returned_binary", async () => {
  const { app } = seedApp("first-run", 0);
  app.claudeBinary = async () => ({ path: "/fake/claude", version: "9.8.7" });
  render(() => <RequestedApp app={app} reducedMotion={() => true} clock={() => 0} />);
  expect(await screen.findByText(/claude 9.8.7/)).toBeTruthy();
  // ui-sdk's Toaster keeps an empty list on the page for the toasts it will show; only a list of recent folders counts here.
  expect(screen.queryAllByRole("list").filter(list => !list.matches('[data-slot="toast-list"]'))).toEqual([]);
});

it("u8334_the_opencode_fact_line_shows_when_it_is_found", async () => {
  const { app } = seedApp("first-run", 0);
  app.opencodeBinary = async () => ({ path: "/fake/opencode", version: "1.2.3" });
  render(() => <RequestedApp app={app} reducedMotion={() => true} clock={() => 0} />);
  expect(await screen.findByText(/opencode 1.2.3 \/fake\/opencode/)).toBeTruthy();
});

it("u8334_an_absent_opencode_names_what_to_install", async () => {
  const { app } = seedApp("first-run", 0);
  app.opencodeBinary = async () => null;
  render(() => <RequestedApp app={app} reducedMotion={() => true} clock={() => 0} />);
  expect(await screen.findByText(windowCopy.opencodeNotFound, { selector: ".ink" })).toBeTruthy();
});

it("u52_the_column_holds_the_action_then_recent_rows_then_engine_lines", async () => {
  const { app } = seedApp("first-run", 0);
  app.recentProjects = async () => ["/repos/one"];
  app.claudeBinary = async () => ({ path: "/fake/claude", version: "9.8.7" });
  render(() => <RequestedApp app={app} reducedMotion={() => true} clock={() => 0} />);
  const action = await screen.findByRole("button", { name: windowCopy.chooseFolder });
  const row = await screen.findByRole("button", { name: "/repos/one" });
  const claude = await screen.findByText(/^claude 9.8.7/);
  const before = (a: Node, b: Node) => Boolean(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);

  expect(before(action, row)).toBe(true);
  expect(before(row, claude)).toBe(true);
  const column = action.closest(".choose-project");

  if (!(column instanceof HTMLElement)) throw new Error("The column is missing");
  expect(within(column).queryByRole("heading")).toBeNull();
});

it("u52_a_recent_row_shows_folder_name_over_a_tilde_path_with_the_full_path_as_its_name", async () => {
  const { app } = seedApp("first-run", 0);
  app.recentProjects = async () => ["/Users/ada/code/payments-api"];
  render(() => <RequestedApp app={app} reducedMotion={() => true} clock={() => 0} />);
  const row = await screen.findByRole("button", { name: "/Users/ada/code/payments-api" });

  expect(Array.from(row.querySelectorAll("span"), span => span.textContent)).toEqual(["payments-api", "~/code/payments-api"]);
});

it("u52_engine_lines_show_the_dotted_version_and_tilde_path_only", async () => {
  const { app } = seedApp("first-run", 0);
  app.claudeBinary = async () => ({ path: "/Users/ada/.local/bin/claude", version: "2.1.3 (Claude Code)" });
  app.opencodeBinary = async () => ({ path: "/Users/ada/bin/opencode", version: "opencode v1.2.3" });
  render(() => <RequestedApp app={app} reducedMotion={() => true} clock={() => 0} />);

  const lines = () => Array.from(document.querySelectorAll(".engine-fact"), line => line.textContent);

  await waitFor(() => expect(lines()).toHaveLength(2));
  expect(lines()).toEqual([windowCopy.claudeBinary("2.1.3", "~/.local/bin/claude"), windowCopy.opencodeBinary("1.2.3", "~/bin/opencode")]);
});
