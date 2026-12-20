import { answerQuestion, questionDialog } from "../shelf/bulkQuestionHarness";
import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent } from "../testing/nodes";
import { copy } from "./copy";
import { mountRail, railCallsTo, rowOf } from "./railFixture";

afterEach(cleanup);

const ci = agent("c", "working", "busy", { place: { type: "github-ci", repo: "acme/app", run: "555", branch: "hum/todo" } });

it("hu15_a_ci_row_shows_the_github_ci_chip", async () => {
  await mountRail([ci, agent("l", "working", "busy")]);
  expect(within(rowOf("c")).getByRole("img", { name: copy.ciMark })).toBeTruthy();
  expect(rowOf("l").querySelector(".row-machine")).toBeNull();
});

it("hu15_stop_on_a_ci_row_stops_the_agent", async () => {
  const { app } = await mountRail([ci]);
  app.handlers["agent.stop"] = () => ({});
  fireEvent.click(within(rowOf("c")).getByRole("button", { name: copy.stop }));
  await questionDialog();
  expect(railCallsTo(app, "agent.stop")).toEqual([]);
  await answerQuestion(true);
  await waitFor(() => expect(railCallsTo(app, "agent.stop")).toEqual([{ id: "c" }]));
});
