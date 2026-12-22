import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { answerQuestion } from "../shelf/bulkQuestionHarness";
import { bubbleCalls, mountBubbles } from "./bubblesFixture";
import { notices } from "../testing/notices";

afterEach(cleanup);

const closeButton = (name: string) => document.querySelector<HTMLButtonElement>(`[aria-label="Close ${name}"]`)!;

const failTerminalTwo = async () => {
  const mounted = await mountBubbles();
  const succeed = mounted.app.handlers["terminal.close"]!;

  mounted.app.handlers["terminal.close"] = (params) => {
    if (params.id === "2") throw new Error("cannot close zsh");

    return succeed(params);
  };

  fireEvent.click(closeButton("zsh"));
  flush();
  await answerQuestion(true);
  await waitFor(() => expect(screen.getByRole("button", { name: "Retry" })).toBeTruthy());

  return { ...mounted, succeed };
};

it("u3661_closing_another_terminal_keeps_the_failed_close_retry", async () => {
  const { app } = await failTerminalTwo();

  fireEvent.click(closeButton("cargo test"));
  flush();
  await answerQuestion(true);
  await waitFor(() => expect(bubbleCalls(app, "terminal.close")).toEqual([{ id: "2" }, { id: "1" }]));
  screen.getByRole("alert", { name: /cannot close zsh/ });
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  flush();
  await answerQuestion(true);
  await waitFor(() => expect(bubbleCalls(app, "terminal.close")).toEqual([{ id: "2" }, { id: "1" }, { id: "2" }]));
});

it("u3661_cancelling_another_close_keeps_the_failed_close_retry", async () => {
  const { app } = await failTerminalTwo();

  fireEvent.click(closeButton("cargo test"));
  flush();
  await answerQuestion(false);
  expect(bubbleCalls(app, "terminal.close")).toEqual([{ id: "2" }]);
  screen.getByRole("alert", { name: /cannot close zsh/ });
  expect(screen.getByRole("button", { name: "Retry" })).toBeTruthy();
});

it("u3661_a_later_failure_replaces_the_earlier_retry", async () => {
  const { app, succeed } = await failTerminalTwo();
  const before = app.handlers["terminal.close"]!;

  app.handlers["terminal.close"] = (params) => {
    if (params.id === "1") throw new Error("cannot close cargo");

    return before(params);
  };

  fireEvent.click(closeButton("cargo test"));
  flush();
  await answerQuestion(true);
  await screen.findByRole("alert", { name: /cannot close cargo/ });
  expect(notices("alert")).toHaveLength(1);
  app.handlers["terminal.close"] = succeed;
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  flush();
  await answerQuestion(true);
  await waitFor(() => expect(bubbleCalls(app, "terminal.close")).toEqual([{ id: "2" }, { id: "1" }, { id: "1" }]));
});
