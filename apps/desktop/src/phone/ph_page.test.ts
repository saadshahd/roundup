// @vitest-environment jsdom
import { resolve } from "node:path";
import { describe, expect, it, vi } from "vitest";
import type { Terminal as Painter } from "@xterm/xterm";
import FRAMES from "./fixtures/oe10-frames.json";

type Row = { id: string; name: string; label: string; waited_ms: number };

type Listing = {
  projects: { project: string; waiting: Row[]; working: number }[];
  last_answer: null | { name: string; at: number };
};

type Model = {
  state: { view: string; ended: string; answered: boolean };
  listing(next: Listing): void;
  open(id: string): void;
  sent(path: string, body: { name: string } | { text: string }): void;
  ended(message: string): void;
  groups(): { project: string; rows: Row[] }[];
  empty(): boolean;
  working(): { project: string; count: number }[];
  markLabel(): string;
  connection(up: boolean): void;
  signedOut(): void;
  close(): void;
};

type Input = { key(name: string): boolean; text(text: string): boolean };

const page = resolve(
  process.cwd(),
  "../../crates",
  ["ru", "pd"].join(""),
  "page",
);

// SAFETY: state.js exports createState with this shape; ph3 and ph6 below call it.
const { createState, createOutput, paintViews } = (await import(/* @vite-ignore */ `${page}/state.js`)) as {
  createState(): Model;
  createOutput(write: (bytes: Uint8Array) => void): { begin(): void; attach(id: string): void; leave(): void; feed(id: string, bytes: Uint8Array): void };
  paintViews(term: Painter): void;
};

// SAFETY: the page's vendored xterm.mjs is the App's @xterm/xterm, whose types these are.
const { Terminal } = (await import(/* @vite-ignore */ `${page}/vendor/xterm.mjs`)) as { Terminal: typeof Painter };

// SAFETY: input.js exports createInput and keyRow with these shapes; ph5 below calls them.
const { createInput, keyRow } = (await import(
  /* @vite-ignore */ `${page}/input.js`
)) as {
  createInput(
    send: (path: string, body: { name: string } | { text: string }) => void,
    connected: () => boolean,
  ): Input;
  keyRow(document: Document, input: Input): HTMLElement;
};

// SAFETY: api.js exports createApi with this shape; ph5 below calls it.
const { createApi } = (await import(/* @vite-ignore */ `${page}/api.js`)) as {
  createApi(deps: {
    fetch: (path: string, init: { signal: AbortSignal }) => Promise<{ ok: boolean; status: number; json(): Promise<null> }>;
    model: Model;
    show(message: string): void;
    hide(): void;
    signedOut(): void;
    sent(): void;
  }): { send(path: string, body: { name: string } | { text: string }): Promise<void> };
};

// SAFETY: draft.js exports createDraft with this shape; ph7 below calls it.
const { createDraft } = (await import(
  /* @vite-ignore */ `${page}/draft.js`
)) as {
  createDraft(): {
    set(p: string): void;
    pick(p: string): void;
    prompt(): string;
    send(
      start: (project: string, prompt: string) => Promise<void>,
    ): Promise<boolean>;
  };
};

const row = (id: string, waited_ms: number): Row => ({
  id,
  name: id,
  label: "Needs you",
  waited_ms,
});

const cellsOf = (term: Painter): string[][] => {
  const buffer = term.buffer.active;

  return Array.from({ length: buffer.length }, (_, row) => {
    const cells = Array.from({ length: term.cols }, (_, col) => buffer.getLine(row)?.getCell(col));

    return cells.map((cell, col) => (cell?.getWidth() === 0 ? cells[col - 1] : cell)?.getChars().trimEnd() ?? "gone");
  });
};

describe("the Phone page", () => {
  it("ph4_output_that_arrives_before_the_open_reply_is_drawn", () => {
    const drawn: number[][] = [];
    const output = createOutput(bytes => drawn.push([...bytes]));
    output.begin();
    output.feed("t1", Uint8Array.of(1));
    output.feed("other", Uint8Array.of(9));
    output.attach("t1");
    output.feed("t1", Uint8Array.of(2));
    output.feed("other", Uint8Array.of(9));
    expect(drawn).toEqual([[1], [2]]);
    output.leave();
    output.feed("t1", Uint8Array.of(3));
    expect(drawn).toEqual([[1], [2]]);
  });

  it.each(Object.entries(FRAMES))("oe10_the_page_holds_every_row_and_width_of_the_daemons_%s_frames", async (_name, steps) => {
    const term = new Terminal({ scrollback: 0 });

    paintViews(term);

    for (const { frame, cells } of steps) {
      await new Promise<void>(done => term.write(frame, done));
      expect(cellsOf(term)).toEqual(cells);
    }
  });

  it("oe10_the_page_paints_the_output_stream_as_it_comes", async () => {
    const term = new Terminal({ scrollback: 0, cols: 6, rows: 2 });

    paintViews(term);
    await new Promise<void>(done => term.write("\x1b[?2026hls\r\n\x1b[?2026l$", done));
    expect(cellsOf(term)).toEqual([["l", "s", "", "", "", ""], ["$", "", "", "", "", ""]]);
  });

  it("ph3_lists_needs_you_by_project_longest_wait_first", () => {
    const model = createState();
    model.listing({
      projects: [
        {
          project: "Home",
          waiting: [row("a", 1000), row("b", 9000)],
          working: 0,
        },
      ],
      last_answer: null,
    });
    expect(model.groups().flatMap((g) => g.rows.map((r) => r.id))).toEqual([
      "b",
      "a",
    ]);
  });

  it("ph3_the_empty_view_counts_working_agents_without_hidden_nodes", () => {
    const model = createState();
    model.listing({
      projects: [
        { project: "Home", waiting: [], working: 2 },
        { project: "Idle", waiting: [], working: 0 },
      ],
      last_answer: null,
    });
    expect(model.empty()).toBe(true);
    expect(model.working()).toEqual([{ project: "Home", count: 2 }]);
  });

  it("ph6_after_an_answer_mark_done_becomes_next", () => {
    const model = createState();
    model.open("a");
    expect(model.markLabel()).toBe("Mark done");
    model.sent("/api/key", { name: "Down" });
    model.sent("/api/key", { name: "Tab" });
    expect(model.markLabel()).toBe("Mark done");
    model.sent("/api/key", { name: "Enter" });
    expect(model.markLabel()).toBe("Next");
    model.open("b");
    model.sent("/api/write", { text: "1" });
    expect(model.markLabel()).toBe("Next");
  });

  it("ph5_keys_take_no_focus_and_nothing_queues_while_reconnecting", () => {
    const send = vi.fn();
    let up = true;
    const input = createInput(send, () => up);
    const row = keyRow(document, input);
    document.body.append(row);
    const buttons = [...row.querySelectorAll("button")];
    expect(buttons.length).toBe(8);

    for (const button of buttons) {
      const down = new MouseEvent("mousedown", {
        bubbles: true,
        cancelable: true,
      });

      button.dispatchEvent(down);
      expect(down.defaultPrevented).toBe(true);
      expect(button.tabIndex).toBe(-1);
    }

    const [esc, tab] = buttons;
    esc?.click();
    expect(send).toHaveBeenCalledWith("/api/key", { name: "Esc" });
    up = false;
    tab?.click();
    input.text("hello");
    up = true;
    input.text("again");
    expect(send).toHaveBeenCalledTimes(2);
    expect(send).toHaveBeenLastCalledWith("/api/write", { text: "again" });
  });

  it("ph5_each_key_sends_its_bytes_on_a_touch_tap_and_a_click_once", () => {
    const send = vi.fn();

    const row = keyRow(
      document,
      createInput(send, () => true),
    );

    document.body.append(row);

    const enter = row.querySelector<HTMLButtonElement>(
      'button[aria-label="Enter"]',
    );

    const start = new Event("touchstart", { bubbles: true, cancelable: true });
    enter?.dispatchEvent(start);
    expect(start.defaultPrevented).toBe(true);
    enter?.dispatchEvent(
      new Event("touchend", { bubbles: true, cancelable: true }),
    );
    expect(send).toHaveBeenCalledTimes(1);
    expect(send).toHaveBeenCalledWith("/api/key", { name: "Enter" });

    send.mockClear();
    enter?.click();
    expect(send).toHaveBeenCalledTimes(1);
  });

  it("ph7_a_draft_survives_closing_the_sheet", async () => {
    const draft = createDraft();
    draft.pick("Home");
    draft.set("fix the build");
    expect(draft.prompt()).toBe("fix the build");
    const failing = vi.fn().mockRejectedValue(new Error("down"));
    await expect(draft.send(failing)).rejects.toThrow();
    expect(draft.prompt()).toBe("fix the build");
    const start = vi.fn().mockResolvedValue(undefined);
    await draft.send(start);
    expect(start).toHaveBeenCalledWith("Home", "fix the build");
    expect(draft.prompt()).toBe("");
  });

  describe("ph5 a failed tap", () => {
    const rig = (fetch: Parameters<typeof createApi>[0]["fetch"]) => {
      const model = createState();
      const show = vi.fn();
      const signedOut = vi.fn();
      const api = createApi({ fetch, model, show, hide: vi.fn(), signedOut, sent: vi.fn() });

      return { model, show, signedOut, key: () => createInput(api.send, () => true).key("Enter") };
    };

    it("ph5_a_401_on_a_key_shows_the_signed_out_state", async () => {
      const { model, signedOut, show, key } = rig(async () => ({ ok: false, status: 401, json: async () => null }));
      key();
      await vi.waitFor(() => expect(signedOut).toHaveBeenCalled());
      expect(model.state.view).toBe("signedout");
      expect(show).not.toHaveBeenCalled();
      model.close();
      expect(model.state.view).toBe("signedout");
    });

    it("ph5_a_failed_or_slow_key_shows_its_cause", async () => {
      const failing = rig(async () => ({ ok: false, status: 502, json: async () => null }));
      failing.key();
      await vi.waitFor(() => expect(failing.show).toHaveBeenCalledWith("Enter didn't reach the Agent: the Mac answered with an error."));

      vi.useFakeTimers();
      // listener-owner: the fake fetch rejects when the page aborts it; the signal dies with the call.
      const slow = rig((_path, { signal }) => new Promise((_resolve, reject) => signal.addEventListener("abort", () => reject(new Error("aborted")))));
      slow.key();
      await vi.advanceTimersByTimeAsync(5000);
      vi.useRealTimers();
      await vi.waitFor(() => expect(slow.show).toHaveBeenCalledWith("Enter didn't reach the Agent: the Mac took over 5 s to answer."));
    });
  });
});
