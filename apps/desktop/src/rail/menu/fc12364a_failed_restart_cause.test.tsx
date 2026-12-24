import { cleanup, fireEvent, screen, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { mode } from "../../testing/nodes";
import { RpcError } from "../../app/seam";
import { refusalWords } from "../../app/copy";
import { failureDetails } from "../../app/refusalCopy";
import { mountRail, rowOf } from "../railFixture";
import { copy } from "../copy";

afterEach(() => { cleanup(); localStorage.clear(); });

it("fc12364a_a_failed_mode_restart_opens_its_cause", async () => {
  const refusal = new RpcError(-32003, "worktree_failed: Git deadline exceeded in plan after 15900 ms");
  const cause = failureDetails(refusal) ?? "";
  const m = await mountRail([mode("mode", "prompt")]);
  m.app.handlers["agent.restartMode"] = () => { throw refusal; };

  fireEvent.click(within(rowOf("mode")).getByRole("button", { name: copy.restart }));
  const headline = await screen.findByText(refusalWords.folder);

  expect(cause).not.toBe("");
  expect(headline.textContent).not.toContain(cause);
  fireEvent.click(screen.getByRole("button", { name: "Details" }));
  const shown = document.querySelectorAll(".failure-details-text");

  expect(shown).toHaveLength(1);
  expect(shown[0]?.textContent).toBe(cause);
});
