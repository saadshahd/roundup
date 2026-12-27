import { cleanup } from "@solidjs/testing-library";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { Terminal } from "@xterm/xterm";
import type { ILink } from "@xterm/xterm";
import { RpcError } from "../app/seam";
import type { OpenTarget } from "../app/seam";
import { door, info, node } from "../testing/nodes";
import { createLinkProvider } from "./linkProvider";
import { trackHyperlinks } from "./hyperlinks";
import type { Core } from "./hyperlinks";
import { absolutePath, findTargets, openPrinted, suffixesLoaded } from "./links";
import { attachLinkGestures, LINK_CLICK_MS } from "./linkGestures";
import type { Printed } from "./links";
import { mountPane } from "./paneHarness";
import { createOpener } from "./open";
import { createFailures } from "./failures";
import { TargetText } from "./TargetText";
import { ConnectedProjectContext } from "../state/connectedProject";
import { render, screen, fireEvent } from "@solidjs/testing-library";
import { createRoot } from "solid-js";
import * as Solid from "solid-js";
import { watchNativeOpen } from "../window/nativeOpen";
import { routeWebLinks } from "../app/webLinks";

afterEach(cleanup);

const printed = (text: string) => findTargets(text).map((found) => text.slice(found.start, found.end));

describe("u365c links an Agent slips", () => {
  const wrapped = "https://roundup://todo/303?project=shark-tank-alternative";
  const spaced = "/Users/me/Library/Application\\ Support/roundup/wt/row.png";

  it("u365c_a_wrapped_roundup_link_opens_the_object", () => {
    const text = `see (${wrapped}).`;
    const [found] = findTargets(text, true);

    expect(text.slice(found!.start, found!.end)).toBe(wrapped);
    expect(found!.printed).toEqual({ kind: "url", url: "roundup://todo/303?project=shark-tank-alternative" });
    expect(findTargets(wrapped)).toEqual([]);
    expect(findTargets("https://example.com/roundup://x", true)[0]?.printed).toEqual({ kind: "url", url: "https://example.com/roundup://x" });
  });

  it("u365c_a_path_with_escaped_spaces_opens_whole", async () => {
    const [whole] = findTargets(`open ${spaced} now`);

    expect(whole!.printed).toEqual({ kind: "path", path: "/Users/me/Library/Application Support/roundup/wt/row.png", line: null });
    expect(findTargets(`${spaced}:42`)[0]?.printed).toMatchObject({ line: 42 });
    expect(printed("/Users/me/Library/Application Support/roundup/wt/row.png")).toEqual(["/Users/me/Library/Application", "Support/roundup/wt/row.png"]);
    expect(printed("a\\ b.ts")).toEqual(["b.ts"]);

    const sent: OpenTarget[] = [];

    await openPrinted(async (target) => { sent.push(target); }, whole!.printed, ["/w"]);

    expect(sent).toEqual([{ kind: "path", path: "/Users/me/Library/Application Support/roundup/wt/row.png", line: null }]);
  });
});

describe("u365 recognised text", () => {
  it("u365_recognises_links_and_paths", () => {
    expect(findTargets("see https://example.com now")[0]?.printed).toEqual({ kind: "url", url: "https://example.com" });
    expect(findTargets("/abs/path/a.ts")[0]?.printed).toEqual({ kind: "path", path: "/abs/path/a.ts", line: null });
    expect(findTargets("at src/a.ts:42:7")[0]?.printed).toEqual({ kind: "path", path: "src/a.ts", line: 42 });
    expect(findTargets("README.md")[0]?.printed).toEqual({ kind: "path", path: "README.md", line: null });

    for (const path of ["/tmp/moo-identity/taste/heading-logo-board.png", "/abs/folder", "/abs/folder/", "/tmp/", "./LICENSE", "/a.c", "/a.Z9", "/.env"]) {
      expect(findTargets(path)[0]?.printed).toEqual({ kind: "path", path, line: null });
    }

    for (const token of ["hello", "1.5", "/", "/clear", "/context", "/hope:compose", "/word", "/word:word", "/LICENSE", "/tmp", "(/clear).", "/root.ts:word", "/word:42", "/word:42:7", "/word.1", "/word.é", "/word.a_b", "/word.a-b"]) {
      expect(printed(token), token).toEqual([]);
    }

    for (const token of ["(/root.ts:42:7).", "'/root.ts:42',"]) {
      expect(findTargets(token)[0]?.printed).toEqual({ kind: "path", path: "/root.ts", line: 42 });
    }
  });

  it("u365_trailing_punctuation_is_not_part_of_a_link", () => {
    expect(printed("(https://example.com/a).")).toEqual(["https://example.com/a"]);
    expect(printed('"https://example.com", next')).toEqual(["https://example.com"]);
    expect(printed("see src/a.ts:42.")).toEqual(["src/a.ts:42"]);
  });
});

const links = (terminal: Terminal, y: number): Promise<ILink[]> => new Promise((resolve) => {
  const provider = createLinkProvider(terminal, (printedTarget) => opened.push(printedTarget));

  provider.provideLinks(y, (found) => resolve(found ?? []));
});

let opened: unknown[] = [];

const written = async (cols: number, text: string): Promise<Terminal> => {
  const term = new Terminal({ cols, rows: 5, allowProposedApi: true });

  await new Promise<void>((resolve) => term.write(text, resolve));

  return term;
};

const click = (link: ILink, init: MouseEventInit) => link.activate(new MouseEvent("click", init), link.text);

describe("u365 the provider", () => {
  it("u365_plain_click_opens_once", async () => {
    opened = [];
    const [link] = await links(await written(80, "go https://example.com ok"), 1);

    click(link!, {});

    expect(opened).toEqual([{ kind: "url", url: "https://example.com" }]);
    expect(link!.range).toEqual({ start: { x: 4, y: 1 }, end: { x: 22, y: 1 } });
  });

  it("u365_wrapped_and_dense_lines_find_each_target", async () => {
    opened = [];
    const dense = Array.from({ length: 20 }, (_, index) => `/p/f${index}.ts`).join(" ");
    const term = await written(60, `${dense}\r\n`);
    const rows = [1, 2, 3, 4].flatMap((y) => [y]);
    const found = (await Promise.all(rows.map((y) => links(term, y)))).flat();
    const texts = new Set(found.map((link) => link.text));

    expect(texts.size).toBe(20);

    const wrapped = found.find((link) => link.range.start.y !== link.range.end.y);

    expect(wrapped).toBeDefined();
    click(wrapped!, { metaKey: true });
    expect(opened).toHaveLength(1);

    const long = await written(20, "https://example.com/a/very/long/link");
    const [whole] = await links(long, 2);

    expect(whole!.text).toBe("https://example.com/a/very/long/link");
    expect(whole!.range.start.y).toBe(1);
    expect(whole!.range.end.y).toBe(2);
  });
});

describe("u365 opening", () => {
  const mount = async (tree = [node("a", { worktree: { path: "/w/a", branch: "b", base: "main", adopted: false } }), door("d", "working", "x"), node("n")]) => {
    const mounted = await mountPane(tree, [info("t-a"), info("t-d"), info("t-n")]);

    for (const id of ["n", "d", "a"]) {
      mounted.connected.rail.select(id);
      await Promise.resolve();
    }

    return mounted;
  };

  it("u365_a_web_link_opens_in_the_browser", async () => {
    const { app, emulators } = await mount();

    emulators.get("t-a")!.clickLink({ kind: "url", url: "https://example.com" });

    await vi.waitFor(() => expect(app.openedTargets).toEqual([{ kind: "url", url: "https://example.com" }]));
  });

  it("u365_an_absolute_path_opens_with_its_line", async () => {
    const { app, emulators } = await mount();

    emulators.get("t-a")!.clickLink({ kind: "path", path: "/abs/path/a.ts", line: 42 });

    await vi.waitFor(() => expect(app.openedTargets).toEqual([{ kind: "path", path: "/abs/path/a.ts", line: 42 }]));
  });

  it("u365_a_relative_path_resolves_against_the_worktree", async () => {
    const { app, emulators } = await mount();

    emulators.get("t-a")!.clickLink({ kind: "path", path: "src/../src/a.ts", line: 42 });

    await vi.waitFor(() => expect(app.openedTargets).toEqual([{ kind: "path", path: "/w/a/src/a.ts", line: 42 }]));
  });

  it("u365_without_a_worktree_it_resolves_against_the_project", async () => {
    const { app, emulators } = await mount();

    emulators.get("t-n")!.clickLink({ kind: "path", path: "src/a.ts", line: null });

    await vi.waitFor(() => expect(app.openedTargets).toEqual([{ kind: "path", path: "/p/src/a.ts", line: null }]));
  });

  it("u365_the_door_and_an_agent_share_one_handler", async () => {
    const { app, emulators } = await mount();

    emulators.get("t-d")!.clickLink({ kind: "path", path: "a.ts", line: null });
    emulators.get("t-a")!.clickLink({ kind: "path", path: "a.ts", line: null });

    await vi.waitFor(() => expect(app.openedTargets.map((target) => target.kind === "path" && target.path)).toEqual(["/p/a.ts", "/w/a/a.ts"]));
  });

  it("u365_other_schemes_open_nothing", async () => {
    const { app, emulators, container } = await mount();

    app.openFailure = new RpcError(-32002, "only http and https links open: file:///x");
    emulators.get("t-a")!.clickLink({ kind: "url", url: "file:///x" });

    await vi.waitFor(() => expect(container.textContent).toContain("only http and https links open"));
    expect(app.openedTargets).toEqual([]);
  });

  it("u6249c_missing_path_is_logged_not_shown", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const { app, emulators, container } = await mount();

    app.openFailure = new RpcError(-32001, "not found: /w/a/gone.ts");
    emulators.get("t-a")!.clickLink({ kind: "path", path: "gone.ts", line: null });

    const logged = () => warn.mock.calls.filter(([line]) => String(line).includes("gone.ts"));
    await vi.waitFor(() => expect(logged()).toHaveLength(1));
    expect(container.querySelector("[role=alert]")).toBeNull();
    expect(app.openedTargets).toEqual([]);
    warn.mockRestore();
  });

  it("u365_paths_fold_dots_and_trailing_slashes", () => {
    expect(absolutePath("/a/b/", "/p")).toBe("/a/b");
    expect(absolutePath("../x", "/p/q")).toBe("/p/x");
    expect(absolutePath("./LICENSE", "/")).toBe("/LICENSE");
  });
});

describe("u365b bare domains", () => {
  beforeAll(() => suffixesLoaded);

  const target = (text: string) => findTargets(text)[0]?.printed;

  it("u365b_a_bare_domain_is_a_link", () => {
    for (const [text, path] of [
      ["legislation.gov.uk", "legislation.gov.uk"],
      ["www.example.com/a", "www.example.com/a"],
      ["example.co.uk/x?y=1", "example.co.uk/x?y=1"],
      ["example.com?y=1.", "example.com?y=1"],
      ["(example.org#top)", "example.org#top"],
    ] as const) {
      expect(target(text), text).toEqual({ kind: "path", path, line: null });
    }

    expect(printed("example.com?y=1")).toEqual(["example.com?y=1"]);
  });

  it("u365b_a_non_suffix_token_stays_plain_text", () => {
    for (const token of ["foo.notatld?x=1", "a.b#c", "v1.2", "a@b.co", "mailto:a@b.co", "example.com:80?x"]) {
      expect(printed(token), token).toEqual([]);
    }

    expect(target("file.txt")).toEqual({ kind: "path", path: "file.txt", line: null });
  });

  const open = (failures: Record<string, RpcError>, bases: string[] = ["/p"]) => {
    const calls: OpenTarget[] = [];

    const openTarget = async (t: OpenTarget) => {
      calls.push(t);

      const failure = failures[t.kind === "url" ? t.url : t.path];

      if (failure) throw failure;
    };

    return { calls, run: (text: string) => openPrinted(openTarget, target(text)!, bases) };
  };

  it("u365b_an_existing_file_named_like_a_domain_opens_the_file", async () => {
    const { calls, run } = open({});

    expect(await run("notes.io")).toBeNull();
    expect(calls).toEqual([{ kind: "path", path: "/p/notes.io", line: null }]);
  });

  it("u365b_a_missing_file_falls_back_to_https", async () => {
    const { calls, run } = open({ "/p/legislation.gov.uk": new RpcError(-32001, "not found") });

    expect(await run("legislation.gov.uk")).toBeNull();
    expect(calls).toEqual([{ kind: "path", path: "/p/legislation.gov.uk", line: null }, { kind: "url", url: "https://legislation.gov.uk" }]);
  });

  it("u6249c_path_tries_likely_homes", async () => {
    const missing = new RpcError(-32001, "not found");
    const { calls, run } = open({ "/w/a/src/a.ts": missing, "/p/src/a.ts": missing }, ["/w/a", "/p", "/w/a"]);

    expect(await run("src/a.ts:42")).toBeNull();
    expect(calls).toEqual([
      { kind: "path", path: "/w/a/src/a.ts", line: 42 },
      { kind: "path", path: "/p/src/a.ts", line: 42 },
      { kind: "path", path: "~/src/a.ts", line: 42 },
    ]);
  });

  it("u365b_a_refused_fallback_shows_its_cause", async () => {
    const { run } = open({ "/p/a.gov.uk": new RpcError(-32001, "not found"), "https://a.gov.uk": new RpcError(-32002, "only http and https links open") });

    expect(await run("a.gov.uk")).toBe("only http and https links open");
  });

  it("u365b_every_link_form_maps_to_its_target", async () => {
    const rows: [string, unknown][] = [
      ["https://example.com/a", { kind: "url", url: "https://example.com/a" }],
      ["/abs/a.ts", { kind: "path", path: "/abs/a.ts", line: null }],
      ["src/a.ts", { kind: "path", path: "/p/src/a.ts", line: null }],
      ["README.md", { kind: "path", path: "/p/README.md", line: null }],
      ["~/notes/a.md", { kind: "path", path: "~/notes/a.md", line: null }],
      ["~/", { kind: "path", path: "~/", line: null }],
      ["src/a.ts:42", { kind: "path", path: "/p/src/a.ts", line: 42 }],
      ["src/a.ts:42:7", { kind: "path", path: "/p/src/a.ts", line: 42 }],
    ];

    for (const [text, expected] of rows) {
      const { calls, run } = open({});

      await run(text);
      expect(calls, text).toEqual([expected]);
    }

    for (const none of ["mailto:a@b.co", "a@b.co"]) expect(printed(none), none).toEqual([]);
  });

  it("u365b_osc8_http_opens_through_open_target", async () => {
    const { app, emulators } = await mountPane([node("n")], [info("t-n")]).then(async (mounted) => {
      mounted.connected.rail.select("n");
      await Promise.resolve();

      return mounted;
    });

    emulators.get("t-n")!.clickLink({ kind: "url", url: "https://example.com/osc" });

    await vi.waitFor(() => expect(app.openedTargets).toEqual([{ kind: "url", url: "https://example.com/osc" }]));
  });
});

describe("u365d boxed rows", () => {
  it("u365d_a_boxed_address_underlines_only_its_own_cells_on_each_row", async () => {
    opened = [];
    const terminal = await written(30, "│ see roundup://pad/Aa?x=1 │\r\n│ &y=2 ok            │");

    for (const row of [1, 2]) {
      const [link] = await links(terminal, row);

      expect(link!.range.start.y).toBe(row);
      expect(link!.range.end.y).toBe(row);
      expect(link!.range.start.x).toBeGreaterThan(2);
      expect(link!.range.end.x).toBeLessThan(row === 1 ? 27 : 7);
      click(link!, {});
    }

    expect(opened).toEqual([{ kind: "url", url: "roundup://pad/Aa?x=1&y=2" }, { kind: "url", url: "roundup://pad/Aa?x=1&y=2" }]);
  });
});

describe("u365d audit", () => {
  const url = "roundup://pad/GPU%20Terminal%20Trial?project=shark-tank-alternative";

  it("u365d_every_link_surface_routes_roundup_in_app", async () => {
    const { app, connected } = await mountPane([node("a")], [info("t-a")]);
    const routed: [string, string][] = [];
    const linkReads = () => app.calls.filter(call => call.method === "link.read").map(call => call.params);

    app.add(connected.project.path);
    app.handlers["link.read"] = () => ({ kind: "agent", id: "a", node: node("a"), digest: null });

    const stopWebLinks = routeWebLinks(document, app);

    const stopNativeOpen = createRoot(dispose => {
      watchNativeOpen({
        solid: Solid, app,
        projects: { active: () => connected.project.path, select: vi.fn(), open: vi.fn() }, connectionOf: () => connected,
        item: () => document.createElement("div"), walk: () => document.createElement("div"), fail: vi.fn(), openShelf: vi.fn(), leaveSettings: vi.fn(),
      });

      return dispose;
    });

    const surfaces = [
      ["terminal", async () => {
        await createOpener(connected, createFailures(), (to, surface) => routed.push([to, surface]))("t-a", { kind: "url", url });
        expect(routed).toEqual([[url, connected.project.path]]);
      }],
      ["ask rows, overview, inbox and asks drawer (TargetText)", async () => {
        render(() => <ConnectedProjectContext value={connected}><TargetText text={`see ${url}`} base="/" objectLinks /></ConnectedProjectContext>);
        const link = screen.getByRole("link", { name: url });

        expect(link.getAttribute("data-native-link")).toBe(connected.project.path);
        fireEvent.click(link);
        await vi.waitFor(() => expect(linkReads()).toEqual([{ url }]));
      }],
      ["pad, board, toasts and the waiting card (a plain anchor)", async () => {
        const anchor = document.body.appendChild(document.createElement("a"));

        anchor.href = url;

        try {
          expect(fireEvent.click(anchor)).toBe(false);
          await vi.waitFor(() => expect(linkReads()).toEqual([{ url }, { url }]));
        } finally {
          anchor.remove();
        }
      }],
    ] as const;

    try {
      for (const [surface, show] of surfaces) {
        await show();
        expect(app.openedTargets, surface).toEqual([]);
        expect(app.attemptedTargets, surface).toEqual([]);
      }
    } finally {
      stopNativeOpen();
      stopWebLinks();
    }
  });
});

describe("u365e headless live cells", () => {
  const OPEN = "\x1b]8;;https://example.com/a\x1b\\";
  const CLOSE = "\x1b]8;;\x1b\\";

  const drive = async (cols: number, data: string) => {
    const terminal = new Terminal({ cols, rows: 6, allowProposedApi: true });

    await new Promise<void>(done => terminal.write(data, done));

    // SAFETY: pinned xterm 6.1 keeps per-cell OSC 8 state on `_core`.
    return { terminal, hyperlinks: trackHyperlinks(terminal as Terminal & { _core: Core }, () => {}) };
  };

  const hits = (run: Awaited<ReturnType<typeof drive>>, row: number) =>
    Array.from({ length: run.terminal.cols }, (_, x) => run.hyperlinks.at({ x, row })).map(link => link ?? undefined);

  it("u365e_headless_vacated_cells_match_nothing", async () => {
    const live = await drive(30, `${OPEN}two words${CLOSE}`);

    expect(hits(live, 0).filter(Boolean).length).toBe(9);
    expect(live.hyperlinks.at({ x: 3, row: 0 })?.range).toEqual({ start: { x: 1, y: 1 }, end: { x: 9, y: 1 } });

    for (const after of ["\x1b[2J", "\x1b[H\x1b[K", "\x1b[Hxxxxxxxxxxxxxxxxxxx", "\x1bc"]) {
      const run = await drive(30, `${OPEN}two words${CLOSE}${after}`);
      expect(hits(run, 0).filter(link => link !== undefined)).toEqual([]);
    }

    const jumped = await drive(30, `${OPEN}\x1b[3;10Hhere${CLOSE}`);

    expect(hits(jumped, 0).filter(link => link !== undefined)).toEqual([]);
    expect(hits(jumped, 1).filter(link => link !== undefined)).toEqual([]);
    expect(jumped.hyperlinks.at({ x: 9, row: 2 })?.range).toEqual({ start: { x: 10, y: 3 }, end: { x: 13, y: 3 } });
  });

  it("u365e_a_disallowed_scheme_stays_plain", async () => {
    for (const uri of ["file:///etc/passwd", "javascript:alert(1)"]) {
      const refused = await drive(30, `\x1b]8;;${uri}\x1b\\https://a.io/x\x1b]8;;\x1b\\`);

      expect(refused.hyperlinks.at({ x: 2, row: 0 }), uri).toBeNull();
    }
  });

  it("u365g_a_wrapped_underline_stops_at_the_last_cell", async () => {
    const run = await drive(10, `${OPEN}abcdefghijklmno${CLOSE}`);

    expect(run.hyperlinks.at({ x: 2, row: 1 })?.range).toEqual({ start: { x: 1, y: 1 }, end: { x: 5, y: 2 } });
  });
});

describe("u365g live ranges", () => {
  it("u365g_numeric_slash_tokens_stay_text", () => {
    for (const text of ["1/2", "3/10", "2026/12/15", "1/2:3"]) expect(printed(text), text).toEqual([]);

    for (const text of ["/1/2", "1/2/", "src/a.ts", "legislation.gov.uk"]) expect(printed(text), text).toEqual([text]);
  });

  it("u365g_boxed_and_table_ranges_stay_on_their_row", async () => {
    opened = [];
    const terminal = await written(30, "│ a/b.ts │ c │");
    const found = await links(terminal, 1);

    expect(found.map(link => [link.range.start.x, link.range.end.x])).toEqual([[3, 8]]);
  });
});

describe("u365h link provider guard", () => {
  it("u365h_the_link_providers_hold_on_every_screen_history", async () => {
    const OPEN = "\x1b]8;;https://example.com/a\x1b\\";
    const CLOSE = "\x1b]8;;\x1b\\";

    const histories = [
      `${OPEN}two words${CLOSE}\x1b[2J`,
      `${OPEN}two words${CLOSE}\x1b[H\x1b[K`,
      `${OPEN}two words${CLOSE}\x1b[Hxxxxxxxxxxxxxxxxxxx`,
      `${OPEN}two words${CLOSE}\x1b[?1049h\x1b[2J\x1b[?1049l`,
      `${OPEN}two words${CLOSE}\x1bc`,
      `${OPEN}\x1b[3;10Hhere${CLOSE}`,
      `${OPEN}abcdefghijklmno${CLOSE}`,
      `${OPEN}unclosed\r\n\r\nplain`,
      "\x1b]8;;file:///x\x1b\\file\x1b]8;;\x1b\\ │ a │ b │ 1/2",
    ];

    let reads = 0;
    let worst = 0;

    for (const [index, history] of histories.entries()) {
      const term = new Terminal({ cols: 10, rows: 6, allowProposedApi: true });

      await new Promise<void>(done => term.write(history, done));

      // SAFETY: pinned xterm 6.1 keeps per-cell OSC 8 state on `_core`.
      const xterm = term as Terminal & { _core: Core };
      const { lines } = xterm._core._bufferService.buffer;
      const get = lines.get.bind(lines);

      lines.get = row => {
        reads++;

        return get(row);
      };

      const hyperlinks = trackHyperlinks(xterm, () => {});

      for (let row = 0; row < term.rows; row++) {
        for (let x = 0; x < term.cols; x++) {
          const before = reads;
          const link = hyperlinks.at({ x, row });

          worst = Math.max(worst, reads - before);

          if (!link) continue;
          const { start, end } = link.range;

          expect(start.x).toBeGreaterThanOrEqual(1);
          expect(end.x).toBeLessThanOrEqual(term.cols);
          expect(term.buffer.active.getLine(start.y - 1)?.getCell(start.x - 1)?.getChars().trim()).not.toBe("");
          expect(term.buffer.active.getLine(end.y - 1)?.getCell(end.x - 1)?.getChars().trim()).not.toBe("");
        }
      }

      const vacated = [0, 1, 2, 4].includes(index) ? Array.from({ length: term.cols }, (_, x) => hyperlinks.at({ x, row: 0 })) : [];

      expect(vacated.filter(Boolean), `history ${index}`).toEqual([]);
    }

    expect(worst).toBeLessThanOrEqual(5 * 6);
  });

  it("u365h_no_shadow_cache_or_second_link_owner", () => {
    const sources = import.meta.glob<string>("./*.{ts,tsx}", { query: "?raw", import: "default", eager: true });

    for (const [file, source] of Object.entries(sources)) {
      if (/\.test\.|_test|harness/.test(file)) continue;
      expect(source, file).not.toMatch(/registerOscHandler\(8|options\.linkHandler\s*=/);
    }
  });
});

const pointed = async (cols: number) => {
  const terminal = new Terminal({ cols, rows: 6, allowProposedApi: true });
  const host = document.createElement("div");
  const screen = document.createElement("div");
  screen.className = "xterm-screen";
  screen.getBoundingClientRect = () => new DOMRect(0, 0, terminal.cols * 10, terminal.rows * 20);
  host.append(screen);
  document.body.append(host);
  const opened: Printed[] = [];
  const stop = attachLinkGestures(terminal, host, printed => opened.push(printed));
  const output = (text: string) => new Promise<void>(done => terminal.write(text, done));
  const at = (column: number, row: number) => ({ bubbles: true, detail: 1, clientX: column * 10 + 5, clientY: row * 20 + 10 });
  const move = (column: number, row: number) => host.dispatchEvent(new MouseEvent("mousemove", at(column, row)));

  const click = (column: number, row: number) => {
    host.dispatchEvent(new MouseEvent("mousedown", at(column, row)));
    host.dispatchEvent(new MouseEvent("mouseup", at(column, row)));
    vi.advanceTimersByTime(LINK_CLICK_MS);
  };

  return { terminal, opened, output, move, click, stop: () => { stop(); host.remove(); terminal.dispose(); } };
};

it("u365_stationary_hover_tracks_output_scroll_and_resize", async () => {
  const view = await pointed(40);
  await view.output("plain text");
  view.move(0, 0);

  const clicked = async (text: string) => {
    await view.output(text);
    vi.useFakeTimers();
    view.click(0, 0);
    vi.useRealTimers();
  };

  await clicked("\x1b[H/tmp/new.ts");
  await clicked("\x1b[2;1H/tmp/scrolled.ts\x1b[S");
  await view.output("\x1b[H\x1b[2K/tmp/next.ts");
  view.terminal.resize(35, 6);
  await clicked("");
  await clicked("\x1b[Hplain words      ");

  expect(view.opened).toEqual(["new", "scrolled", "next"].map(name => ({ kind: "path", path: `/tmp/${name}.ts`, line: null })));
  view.stop();
});

it("u365_wrapped_targets_open_from_each_row_without_punctuation", async () => {
  const cols = 40;
  const path = "/tmp/" + "a".repeat(cols + 15) + ".ts";
  const view = await pointed(cols);
  await view.output(`see ${path}, next`);
  vi.useFakeTimers();

  view.click(6, 0);
  view.click(2, 1);
  view.click(4 + path.length - cols, 1);
  vi.useRealTimers();

  expect(view.opened).toEqual([{ kind: "path", path, line: null }, { kind: "path", path, line: null }]);
  view.stop();
});
