import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { CONFLICT_CODE, RpcError } from "../../app/seam";
import { enginesStatus, engineRow } from "../../testing/enginesStatus";
import { door } from "../../testing/nodes";
import { mountRail, railCallsTo, rowOf } from "../railFixture";

afterEach(cleanup);

it("con6_a_live_door_shows_why_continue_on_was_refused", async () => {
  const live = door("w", "error", "limit reached", { engine: "agy", has_conversation: true, terminal_id: "t1" });
  const terminal = { id: "t1", running: true, owner: "w", title: "", status: null };
  const status = enginesStatus([engineRow("claude-code", "Claude Code"), engineRow("agy", "Agy")], "claude-code");
  const { app, rail } = await mountRail([live], [terminal as never], undefined, undefined, {}, [], undefined, seam => { seam.handlers["engines.status"] = () => status; });
  await rail.settled();
  app.handlers["rail.startDoor"] = () => { throw new RpcError(CONFLICT_CODE, "w refused the switch"); };

  fireEvent.contextMenu(rowOf("w"), { clientX: 1, clientY: 1 });
  await app.pickMenu("Claude Code · next");

  await waitFor(() => expect(railCallsTo(app, "rail.startDoor")).toHaveLength(1));
  await waitFor(() => expect(document.body.textContent).toContain("w refused the switch"));
});
