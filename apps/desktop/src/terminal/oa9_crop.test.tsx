import { cleanup, render } from "@solidjs/testing-library";
import { Terminal } from "@xterm/xterm";
import { flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ConnectedProjectContext } from "../state/connectedProject";
import { WritingContext } from "../state/writing";
import { info, node } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { createCropFit } from "./cropFit";
import type { EmulatorFactory } from "./emulator";
import { lazyEmulators } from "./lazyEmulator";
import { Pane } from "./Pane";
import { connectFakeProject, fakeEmulators } from "./paneHarness";

afterEach(cleanup);

describe("oa9 crop", () => {
  it("oa9_an_opencode_terminal_crops_its_own_indent_and_another_engine_crops_none", async () => {
    const { connected } = await connectFakeProject(
      [node("a", { engine: "opencode" }), node("b", { engine: "claude-code" })],
      [info("t-a"), info("t-b")],
    );

    const { factory, made } = fakeEmulators();
    const load = Promise.withResolvers<EmulatorFactory>();

    render(() => (
      <ToastHost>
        <WritingContext value={null}>
          <ConnectedProjectContext value={connected}>
            <Pane createEmulator={lazyEmulators(() => load.promise)} />
          </ConnectedProjectContext>
        </WritingContext>
      </ToastHost>
    ));

    connected.rail.select("a");
    flush();
    load.resolve(factory);
    await vi.waitFor(() => expect(made.get("t-a")?.crop).toEqual({ cols: 2, rows: 1 }));

    connected.rail.select("b");
    flush();
    await vi.waitFor(() => expect(made.get("t-b")?.crop).toEqual({ cols: 0, rows: 0 }));

    const first = made.get("t-a");

    expect(first).toBeDefined();

    if (first) first.crop = { cols: 0, rows: 0 };
    connected.rail.select("a");
    flush();
    expect(first?.crop).toEqual({ cols: 2, rows: 1 });

    const host = document.createElement("div");
    const terminal = new Terminal();
    const fitter = createCropFit(terminal, host);

    fitter.setCrop({ cols: 2, rows: 1 });
    expect(host.hasAttribute("data-crop")).toBe(true);
    expect(host.style.getPropertyValue("--crop-cols")).toBe("2");
    expect(host.style.getPropertyValue("--crop-rows")).toBe("1");

    fitter.setCrop({ cols: 0, rows: 0 });
    expect(host.hasAttribute("data-crop")).toBe(false);
    expect(host.style.getPropertyValue("--crop-cols")).toBe("");
    terminal.dispose();
  });
});
