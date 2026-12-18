// U198’s description parsing and workstream resolution remain in Rust. This
// inventoried real-Daemon fixture now proves U5483c’s Adapter → Rail path.
import type { SignalParams } from "@contracts/agent/SignalParams";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { cleanup, fireEvent, render, waitFor, within } from "@solidjs/testing-library";
import { createComponent, createSignal } from "solid-js";
import { expect, it } from "vitest";
import { connectProject, ConnectedProjectContext } from "../state/connectedProject";
import { doorOf } from "../testing/nodes";
import { startRealDaemon } from "../testing/realDaemonFixture";
import { createServedApp } from "../testing/realSeam";
import { Rail } from "../rail/Rail";
import { rowNames, rowOf } from "../rail/railFixture";
import { ToastHost } from "./toastHost";

it("u5940a_adapter_text_and_questions_do_not_protect_a_settled_child", async () => {
  // Use the same vendor as rupd's b50_note_inbox observer: a real PTY,
  // messaging socket, hook commands and a byte log, with no model involved.
  const vendor = await mkdtemp(join(tmpdir(), "u5483-vendor-"));
  const binary = join(vendor, "claude");
  await writeFile(binary, await readFile(resolve("../../crates/rupd/tests/support/fake_claude.txt")), { mode: 0o755 });
  await writeFile(join(vendor, "protocol"), "1");
  const real = await startRealDaemon({ ROUNDUP_CLAUDE_BIN: binary });

  try {
    const app = createServedApp(real.base);
    const calls: string[] = [];
    const rpc = app.rpc;
    app.rpc = (method, params) => {
      calls.push(method);

      return rpc(method, params);
    };

    const questions: unknown[] = [];
    app.ask = async question => {
      questions.push(question);

      return false;
    };

    const home = await app.rpc("rail.createWorkstream", { name: "Home", parent: null });
    const child = await app.rpc("agent.spawn", { name: "Child", cwd: real.dir, parent: home.id, prompt: null });
    await waitFor(async () => {
      const terminal = await app.rpc("terminal.read", { id: doorOf(child)!.terminal_id!, after: 0, reader: null, max: null });
      expect(terminal.text).toContain("READY");
    });
    const [now, setNow] = createSignal(Date.now());
    const connected = await connectProject(app, { name: "Project", path: real.dir }, () => true, now);
    render(() => createComponent(ToastHost, { get children() { return createComponent(ConnectedProjectContext, { value: connected, get children() { return createComponent(Rail, {}); } }); } }));
    const openHome = () => within(rowOf("Home")).queryByRole("button", { name: "Expand" }) && fireEvent.click(within(rowOf("Home")).getByRole("button", { name: "Expand" }));

    await waitFor(() => expect(rowNames()).toContain("Home"));
    openHome();
    await waitFor(() => expect(rowNames()).toContain("Child"));

    const typed = () => readFile(join(vendor, "typed.bin")).catch(error => {
      if (error.code === "ENOENT") return Buffer.alloc(0);
      throw error;
    });

    const before = await typed();
    const callStart = calls.length;
    const signal = (payload: SignalParams["payload"]) => app.rpc("agent.signal", { id: child.id, attempt: doorOf(child)!.attempt!, payload });

    // Real Adapter input classes, including a question beyond a displayed excerpt.
    // The Rail never receives or inspects these strings. A7180: the Daemon reads a Stop that asks
    // the user and shows it needs-you, which stays shown like any native needs-you.
    const replies: [string | undefined, boolean][] = [
      ["Should I publish three pages or five", true],
      ["Published the pages", false],
      [`${"Context line\n".repeat(80)}Should I publish three pages or five`, true],
      [undefined, false],
      ["", false],
    ];

    for (const [turn, [reply, asks]] of replies.entries()) {
      const promptId = `u5483-${turn}`;
      await signal({ hook_event_name: "UserPromptSubmit", prompt_id: promptId, prompt: "Continue" });
      await waitFor(() => expect(doorOf(connected.rail.nodes.find(node => node.id === child.id))?.status?.kind).toBe("working"));
      openHome();
      await waitFor(() => expect(rowNames()).toContain("Child"));
      await signal({ hook_event_name: "Stop", prompt_id: promptId, last_assistant_message: reply });
      await waitFor(() => {
        const node = doorOf(connected.rail.nodes.find(node => node.id === child.id));
        expect(node?.status?.kind).toBe(asks ? "needs-you" : "idle");
        expect(node?.final_text?.kind).toBe(reply === undefined ? "unknown" : reply === "" ? "empty" : "present");
      });
      const node = doorOf(connected.rail.nodes.find(node => node.id === child.id))!;
      setNow(node.status!.since + 300_000);

      if (asks) {
        expect(node.status!.label).toMatch(/^asks: /);
        expect(rowNames()).toContain("Child");
      } else {
        openHome();
        await waitFor(() => expect(rowNames()).not.toContain("Child"));
      }
    }

    expect(await typed()).toEqual(before);
    expect(calls.slice(callStart).filter(method => method === "terminal.write" || method === "message.send")).toEqual([]);
    expect(questions).toEqual([]);
    expect(await app.rpc("message.list", { to: null, status: null })).toEqual([]);
    await app.rpc("agent.stop", { id: child.id });
  } finally {
    cleanup();
    await real.stop();
    await rm(vendor, { recursive: true, force: true });
  }
}, 120_000);
