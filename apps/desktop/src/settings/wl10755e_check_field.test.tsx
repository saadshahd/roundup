import { ToastHost } from "../testing/toastHost";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ProjectPage } from "./ProjectPage";
import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { mountRail, railCallsTo, settled } from "../rail/railFixture";

afterEach(cleanup);

const mount = async (check: string | null, refuse = false, on = true) => {
  const mounted = await mountRail([]);
  mounted.app.handlers["project.get"] = () => ({ worktrees: { on, check }, mcp: { on: true }, machine: null, models: { roles: [] } });
  mounted.app.handlers["project.setWorktrees"] = () => {
    if (refuse) throw new Error("The check must not be empty shell.");

    return null;
  };

  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}><ProjectPage /></ConnectedProjectContext></ToastHost>);

  return { app: mounted.app, input: async () => await screen.findByLabelText<HTMLTextAreaElement>("Check before landing") };
};

it("wl10755e_the_project_page_shows_the_check", async () => {
  const { input } = await mount("npm test");

  await waitFor(async () => expect((await input()).value).toBe("npm test"));
});

it("wl10755e_saving_the_check_sends_it_without_on", async () => {
  const { app, input } = await mount("npm test");
  const field = await input();

  await waitFor(() => expect(field.value).toBe("npm test"));
  fireEvent.input(field, { target: { value: "cargo test" } });
  fireEvent.keyDown(field, { key: "Enter" });
  fireEvent.blur(field);

  await waitFor(() => expect(railCallsTo(app, "project.setWorktrees")).toEqual([{ on: null, check: "cargo test", project: null }]));
  await settled();

  fireEvent.input(field, { target: { value: "" } });
  fireEvent.blur(field);

  await waitFor(() => expect(railCallsTo(app, "project.setWorktrees")).toEqual([{ on: null, check: "cargo test", project: null }, { on: null, check: null, project: null }]));
});

it("wl10755e_a_refused_check_keeps_the_old_value_and_says_why", async () => {
  const { input } = await mount("npm test", true);
  const field = await input();

  await waitFor(() => expect(field.value).toBe("npm test"));
  fireEvent.input(field, { target: { value: "bad" } });
  fireEvent.blur(field);

  expect((await screen.findAllByText(/must not be empty shell/)).length).toBeGreaterThan(0);
  expect(field.value).toBe("npm test");
});

it("u11215b_the_switch_sets_worktrees_on_without_the_check", async () => {
  const { app } = await mount("npm test", false, false);
  const toggle = await screen.findByRole("switch", { name: "Give each Agent its own Worktree" });

  expect(toggle.getAttribute("aria-checked")).toBe("false");
  await waitFor(() => expect(toggle.hasAttribute("disabled") || toggle.getAttribute("aria-disabled") === "true").toBe(false));
  fireEvent.click(toggle);
  await waitFor(() => expect(railCallsTo(app, "project.setWorktrees")).toEqual([{ on: true, check: null, project: null }]));
});

it("u11215b_the_check_field_is_disabled_while_the_switch_is_off", async () => {
  const { input } = await mount("npm test", false, false);
  const field = await input();

  await waitFor(() => expect(field.disabled).toBe(true));
  await waitFor(() => expect(field.value).toBe("npm test"));
  expect(field.placeholder).toBe("just check");
  fireEvent.click(await screen.findByRole("switch", { name: "Give each Agent its own Worktree" }));
  await waitFor(() => expect(field.disabled).toBe(false));
});
