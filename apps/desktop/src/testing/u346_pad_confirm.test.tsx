// @vitest-environment jsdom
import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { expect, it } from "vitest";
import { openPad, openShelf, waitForReload } from "../pads/padsFixture";
import { RpcError } from "../app/seam";

// jsdom has no layout, so the editor's scroll-to-selection asks a Range for rects it cannot give.
Range.prototype.getClientRects ??= () => document.body.getClientRects();

Range.prototype.getBoundingClientRect ??= () => document.body.getBoundingClientRect();

it("p2544d_stale_write_without_event_keeps_draft", async () => {
  const pad = { incarnation: "original-notes", name: "notes", text: "original", revision: 1, updated_at: 0, home: null, creator: { kind: "user" as const, id: "you", parent: null }, visibility: "shown" as const };
  const { app } = await openShelf([pad]);
  const remote = { ...pad, text: "original remote", revision: 2 };
  const intervening = { ...pad, text: "original remote intervening", revision: 3 };
  app.handlers["pad.list"] = () => [pad];
  app.handlers["pad.read"] = () => pad;
  // Replies are supplied facts. Rust's p2544d_write_revision_guard owns atomic storage refusal.
  app.handlers["pad.write"] = () => { throw new RpcError(-32003, "pad notes is at revision 2"); };

  const calls = app.calls;

  try {
    const field = await openPad("notes");

    // No pad.changed Event precedes either stale reply.
    app.handlers["pad.list"] = () => [remote];
    app.handlers["pad.read"] = () => remote;
    fireEvent.input(field, { target: { value: "my draft" } });
    flush();
    fireEvent.focusOut(field);
    await screen.findByText("Use theirs");
    await waitFor(() => expect(screen.queryByText(/pad notes is at revision/)).toBeNull());
    await waitForReload(app);
    expect(field.value).toBe("my draft");
    expect(calls.filter((call) => call.method === "pad.write")).toEqual([
      { method: "pad.write", params: { name: "notes", text: "my draft", expectedRevision: 1, expectedIncarnation: pad.incarnation } },
    ]);
    app.handlers["pad.list"] = () => [intervening];
    app.handlers["pad.read"] = () => intervening;
    app.handlers["pad.write"] = () => { throw new RpcError(-32003, "pad notes is at revision 3"); };

    fireEvent.click(screen.getByText("Keep mine"));
    await waitForReload(app, 2);
    expect(screen.queryByText(/pad notes is at revision/)).toBeNull();
    expect(calls.filter((call) => call.method === "pad.write").at(-1)?.params).toEqual({
      name: "notes", text: "my draft", expectedRevision: 2, expectedIncarnation: pad.incarnation,
    });
    expect(field.value).toBe("my draft");
    // Observation window: PadDrawer.tsx debounces autosave at 500 ms; a conflict must suppress it.
    await new Promise((done) => setTimeout(done, 550));
    expect(calls.filter((call) => call.method === "pad.write")).toHaveLength(2);
    fireEvent.click(screen.getByText("Use theirs"));
    await waitFor(() => expect(field.value).toBe("original remote intervening"));
    expect(screen.queryByText(/pad notes is at revision/)).toBeNull();
    app.handlers["pad.write"] = () => ({ ...intervening, text: "after choice", revision: 4 });
    fireEvent.input(field, { target: { value: "after choice" } });
    flush();
    fireEvent.focusOut(field);
    await waitFor(() => expect(calls.filter((call) => call.method === "pad.write")).toEqual([
      { method: "pad.write", params: { name: "notes", text: "my draft", expectedRevision: 1, expectedIncarnation: pad.incarnation } },
      { method: "pad.write", params: { name: "notes", text: "my draft", expectedRevision: 2, expectedIncarnation: pad.incarnation } },
      { method: "pad.write", params: { name: "notes", text: "after choice", expectedRevision: 3, expectedIncarnation: pad.incarnation } },
    ]));
    // A list row carries no text: the open and each changed Revision (remote, intervening) are each one read.
    expect(calls.filter((call) => call.method === "pad.read")).toHaveLength(3);
  } finally {
    cleanup();
  }
}, 180_000);

it("p2544e_reopen_saved_agent_work", async () => {
  const { execFile } = await import("node:child_process");
  const { promisify } = await import("node:util");
  const { mkdtemp, rm, mkdir, writeFile } = await import("node:fs/promises");
  const { join, resolve } = await import("node:path");
  const { tmpdir } = await import("node:os");
  const { startRealDaemon } = await import("./realDaemonFixture");
  const { createServedApp } = await import("./realSeam");
  const { agentBrowserExecutable } = await import("./chromePage");
  const { editWalk } = await import("../pads/editWalkBrowser");
  const report = await mkdtemp(join(tmpdir(), "p2544e-tool-"));

  const profile = join(report, "browser");
  const execute = promisify(execFile);
  const session = `p2544e-${process.pid}`;
  const browser = async (...args: string[]) => (await execute(agentBrowserExecutable, ["--session", session, ...args], { timeout: 60_000 })).stdout;
  const evaluate = async (source: string) => JSON.parse(await browser("eval", source));
  const visualSource = 'Agent prose.\n\n```mermaid\ngraph LR\nA-->B\n```\n\n```excalidraw\n{"type":"excalidraw","elements":[]}\n```\n\nTail prose.\n';

  const real = await startRealDaemon({
    FAKE_CLAUDE_RUN: JSON.stringify([[resolve(process.cwd(), "../../target/debug/rup"), "pad", "create", "agent-work", "--text", visualSource, "--visibility", "shown"]]),
    FAKE_CLAUDE_RUN_REPORT: join(report, "calls.json"),
  }, true);

  try {
    await browser("--profile", profile, "open", "about:blank");
    await browser("set", "viewport", "1512", "950");
    await browser("set", "media", "dark");
    const app = createServedApp(real.base);
    const home = await app.rpc("rail.createWorkstream", { name: "Pad review", parent: null });

    const agent = await app.rpc("agent.spawn", {
      cwd: real.dir, parent: home.id, prompt: null,
      order: { kind: "work", ask: "Produce the review Pad", limits: [] },
    });

    await expect.poll(() => app.rpc("pad.list", null), { timeout: 30_000 }).toMatchObject([
      { name: "agent-work", home: home.id, revision: 1 },
    ]);
    expect(await app.rpc("pad.read", { name: "agent-work" })).toMatchObject({ text: visualSource });

    // Mount once on the existing seam so editing and reopening use the same App.
    // The fixture owns the real Daemon's shutdown/restart; native close is accepted here.
    await browser("open", `${real.base}/__daemon/open`);
    await evaluate(`(async () => {
      const source = await (await fetch('/src/App.tsx')).text();
      const { render } = await import(source.split('"').find(path => path.includes('/deps/@solidjs_web.js')));
      const { App } = await import('/src/App.tsx');
      const { createServedApp } = await import('/src/testing/realSeam.ts');
      const { useBrowserStorage } = await import('/src/state/storage.ts');
      await Promise.all(['/src/tokens.css', '/src/styles.css', '/src/scrollbar.css'].map(path => import(path)));
      // Restore Pads directly so the unused default Todos tab never mounts.
      localStorage.setItem('roundup:viewer', JSON.stringify({ frame: { open: true, tab: 'pads', maximised: false } }));
      useBrowserStorage(localStorage);
      const served = createServedApp(location.origin);
      const app = { ...served, ask: async () => true, closeProject: async () => {}, chooseProjectPath: async () => ${JSON.stringify(real.dir)} };
      document.body.replaceChildren();
      const root = document.createElement('div');
      root.style.height = '100vh';
      document.body.append(root);
      render(() => App({ app, initialShelfOpen: true, reducedMotion: () => true, clock: Date.now }), root);
      return true;
    })()`);

    let currentName = "agent-work";

    const openRealPad = async () => {
      await browser("wait", `.rail-row[data-id='${home.id}']`);

      if (await evaluate("document.querySelector('#shelf-tab-pads').getAttribute('aria-expanded')") !== "true") await browser("click", "#shelf-tab-pads");
      // The agent's Pad lists in a closed fold (U7499a).
      await browser("wait", "--fn", "(() => { document.querySelectorAll('.pads-count-line[aria-expanded=false]').forEach(fold => fold.click()); return !!document.querySelector('[data-shelf-row] .pad-name'); })()");
      await browser("click", "[data-shelf-row] .pad-name");
      await browser("press", "Enter");
      await editWalk(browser);
      await browser("wait", ".ProseMirror[role=textbox]");
      // DrawerHost and styles.css's Shelf transitions finish independently before the next pointer input.
      // Readiness comes after the lazy editor mounts, so its layout participates in the settled frame.
      // Overlay thumbs follow a ScrollTimeline; only the wall-clock transitions finish at rest.
      await evaluate(`(async () => {
        await Promise.all(document.getAnimations()
          .filter(animation => animation.timeline === document.timeline && animation.effect.getComputedTiming().iterations !== Infinity)
          .map(animation => animation.finished));
        return true;
      })()`);
    };

    await openRealPad();
    expect(await evaluate("document.querySelector('.ProseMirror').getAttribute('contenteditable')")).toBe("true");
    await browser("focus", ".ProseMirror");
    await browser("press", "Control+Home");
    await browser("keyboard", "type", "Reviewed ");
    const expected = `Reviewed ${visualSource}`;

    await expect.poll(() => app.rpc("pad.read", { name: "agent-work" }), { timeout: 30_000 }).toMatchObject({ text: expected, revision: 2 });

    expect(await app.rpc("pad.read", { name: "agent-work" })).toMatchObject({ text: expected, revision: 2 });
    await browser("click", ".drawer .close");
    await browser("wait", "--fn", "!document.querySelector('.pad-body')");
    await browser("focus", ".pad-name");
    await browser("press", "F2");
    await browser("wait", ".row-name-editor input");
    await browser("fill", ".row-name-editor input", "reviewed-work");
    await browser("press", "Enter");
    currentName = "reviewed-work";
    await browser("wait", "--fn", "document.querySelector('.pad-name')?.textContent === 'reviewed-work'");
    const destination = await app.rpc("rail.createWorkstream", { name: "Reviewed", parent: null });
    await app.rpc("pad.move", { name: currentName, home: destination.id });
    // The moved Pad lists in its new group's closed fold (U7499a).
    await browser("wait", "--fn", `(() => { document.querySelectorAll('.pads-count-line[aria-expanded=false]').forEach(fold => fold.click()); return document.querySelector('[data-pad="reviewed-work"]')?.closest('[data-shelf-group]')?.dataset.shelfGroup === ${JSON.stringify(destination.id)}; })()`);
    await browser("wait", `[data-path='${real.dir}']`);
    await browser("click", `[data-path='${real.dir}'] button[aria-label^='Close ']`);
    await browser("wait", "--fn", "!document.querySelector('.project-tab')");
    await real.restart();
    await browser("find", "role", "button", "click", "--name", "Choose Project…", "--exact");
    await openRealPad();
    await browser("wait", ".visual-mermaid svg");
    await browser("wait", ".visual-drawing .excalidraw");
    expect(await evaluate("document.querySelector('.ProseMirror p')?.textContent")).toBe(expected.split("\n")[0]);
    expect(await app.rpc("pad.read", { name: currentName })).toMatchObject({ text: expected, revision: 2, home: destination.id, visibility: "shown" as const });
    const evidence = process.env.ROUNDUP_PAD_EVIDENCE;

    if (evidence) {
      await mkdir(evidence, { recursive: true });
      await browser("screenshot", join(evidence, "real-daemon-reopened.png"));
      await writeFile(join(evidence, "real-daemon-reopened.json"), JSON.stringify({
        agent: agent.id, workstream: home.id,
        pad: await app.rpc("pad.read", { name: currentName }),
        checks: await evaluate("(async () => (await import('/src/testing/checks.ts')).runChecks())()"), native_claim: false,
      }));
    }
  } finally {
    try {
      await browser("close");
    } finally {
      try { await real.stop(); } finally { await rm(report, { recursive: true, force: true }); }
    }
  }
}, 300_000);
