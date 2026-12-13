import { cleanup } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, describe, expect, it } from "vitest";
import { mountPane } from "./paneHarness";
import { info, node } from "../testing/nodes";

afterEach(cleanup);

describe("oa9 crop", () => {
  it("oa9_an_opencode_terminal_crops_its_own_indent_and_another_engine_crops_none", async () => {
    const { connected, emulators } = await mountPane([node("a", { engine: "opencode" }), node("b", { engine: "claude-code" })], [info("t-a"), info("t-b")]);

    connected.rail.select("a");
    flush();
    connected.rail.select("b");
    flush();

    expect(emulators.get("t-a")?.crop).toEqual({ cols: 2, rows: 1 });
    expect(emulators.get("t-b")?.crop).toEqual({ cols: 0, rows: 0 });
  });
});
