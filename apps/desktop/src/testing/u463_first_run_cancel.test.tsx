import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { projectMenu } from "./menuProbe";
import { createFakeApp } from "./fakeApp";
import { RequestedApp as App } from "./requestedApp";

afterEach(cleanup);

it("u463_cancel_keeps_first_run_and_the_next_choice_opens_the_project", async () => {
  const app = createFakeApp();
  const chosen: (string | null)[] = [null, "/Users/me/repos/payments-api"];
  app.chooseProjectPath = () => Promise.resolve(chosen.shift() ?? null);
  render(() => <App app={app} reducedMotion={() => false} clock={() => 0} />);
  const choose = await screen.findByText("Choose Project…");

  fireEvent.click(choose);
  await waitFor(() => expect(chosen).toHaveLength(1));
  fireEvent.click(await screen.findByText("Choose Project…"));

  await waitFor(() => expect(projectMenu.path).toBe("/Users/me/repos/payments-api"));
});
