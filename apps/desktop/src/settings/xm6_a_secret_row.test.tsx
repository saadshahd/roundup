import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ToastHost } from "../testing/toastHost";
import { mountRail, railCallsTo } from "../rail/railFixture";
import { copy } from "./copy";
import { ExtensionPage } from "./ExtensionPage";

afterEach(cleanup);

it("xm6_a_secret_reads_back_only_as_set_or_not_set", async () => {
  const mounted = await mountRail([]);
  let state = "not set";

  mounted.app.handlers["extension.settings"] = () => ({ dir: "really", on: true, description: null, waiting: [], settings: [{ name: "key", label: "Decision-model key", type: "secret", default: "", value: state, choices: null }] });
  mounted.app.handlers["extension.setSecret"] = () => { state = "set"; return null; };

  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}><ExtensionPage connection={mounted.connected} dir="really" name="really" /></ConnectedProjectContext></ToastHost>);

  const field = await screen.findByLabelText<HTMLInputElement>("Decision-model key");

  expect(field.type).toBe("password");
  expect(screen.getByText(copy.secretNotSet)).toBeTruthy();

  fireEvent.input(field, { target: { value: "sk-hunter2" } });
  fireEvent.click(screen.getByRole("button", { name: copy.secretSave }));

  await waitFor(() => expect(screen.getByText(copy.secretSet)).toBeTruthy());
  expect(railCallsTo(mounted.app, "extension.setSecret")).toEqual([{ dir: "really", name: "key", value: "sk-hunter2" }]);
  await waitFor(() => expect(screen.getByLabelText<HTMLInputElement>("Decision-model key").value).toBe(""));
  expect(document.body.textContent).not.toContain("sk-hunter2");
});
