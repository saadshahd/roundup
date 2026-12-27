import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { notices } from "../testing/notices";
import { AGENT, openPad, openShelf, padOf, RpcError } from "./padsFixture";

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); });

it("u5561b_failed_save_keeps_the_edited_agent_details", async () => {
  const source = "Lead\n\n<details>\n<summary>For Agents</summary>\n\nEvidence.\n\n</details>";
  const { app, connected, state } = await openShelf([padOf("notes", AGENT, source)]);
  app.handlers["pad.write"] = () => { throw new RpcError(-32603, "restore write access"); };

  const textarea = () => waitFor(() => document.querySelector<HTMLTextAreaElement>("details[data-pad-agents] textarea") ?? Promise.reject(new Error("no details")));
  await openPad("notes");
  const draft = " Agent evidence after a failed save. ";
  fireEvent.input(await textarea(), { target: { value: draft } });
  await waitFor(() => expect(notices("alert")).not.toHaveLength(0), { timeout: 3000 });
  expect((await textarea()).value).toBe(draft);
  expect(state.pads[0]?.text).toBe(source);

  connected.padCentre.close();
  await waitFor(() => expect(document.querySelector("details[data-pad-agents]")).toBeNull());
  await openPad("notes");

  expect((await textarea()).value).toBe(draft);
});
