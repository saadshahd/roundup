import { copy as feedbackCopy } from "../feedback/copy";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { RequestedApp as App } from "../testing/requestedApp";
import { rowOf } from "../rail/railFixture";
import { createFakeApp } from "../testing/fakeApp";
import { agent, info, mode, workstream } from "../testing/nodes";
import type { EmulatorFactory } from "../terminal/emulator";
import { CHORDS, LEADER, pressOf, CHORD_ROWS, LEADER_ROWS } from "./chords";
import { flush } from "solid-js";
import { endLeader } from "./registry";
import { chunkImports, loadChunksOnIdle } from "../app/idleChunks";

afterEach(cleanup);

/** A terminal screen with a focusable field, standing in for xterm's helper textarea (as in `u41_app.test.tsx`). */
const focusableEmulator = (): EmulatorFactory => () => {
  const field = document.createElement("textarea");

  return {
    write: () => {},
    setSize: () => {},
    setFontSize: () => {},
    reset: () => {},
    selection: () => "",
    turns: () => [],
    selectTurn: () => {},
    onLink: () => {},
    paste: () => {},
    onInput: () => {},
    show: (host) => {
      host.replaceChildren(field);

      return { cols: 80, rows: 24 };
    },
    fit: () => ({ cols: 80, rows: 24 }),
    focus: () => field.focus(),
    isAtBottom: () => true,
    onScroll: () => {},
    scrollToBottom: () => {},
    dispose: () => {},
  };
};

const open = async (prompt = "") => {
  const app = createFakeApp();
  // AF8717a: an Agent's removal asks nothing, so a probe of the remove chord would remove it; "team" runs a Terminal and asks.
  app.handlers["terminal.list"] = () => [info("7", { owner: "team" })];
  app.opened.project = { name: "p", path: "/p" };
  app.handlers["terminal.snapshot"] = () => ({ cols: 80, rows: 24, after: 0, data: "" });
  app.handlers["rail.tree"] = () => [
    mode("w", prompt, { name: "lead" }),
    // U4547e: a Workstream gives the free root Agent a Move destination.
    workstream("team"),
    ...["a", "b", "c", "d", "e", "f", "g", "h", "i"].map((id) => agent(id, "idle", "x", { parent: id === "i" ? null : "w" })),
  ];

  app.handlers["agent.restartMode"] = () => mode("w", prompt, { name: "lead" });

  render(() => <App app={app} reducedMotion={() => false} clock={() => 0} createEmulator={focusableEmulator()} />);
  await waitFor(() => rowOf("a"));

  return app;
};

const help = (): HTMLElement | null => document.querySelector<HTMLElement>(".help");

const question = (target: Element): boolean => {
  const press = new KeyboardEvent("keydown", { key: "?", shiftKey: true, bubbles: true, cancelable: true });

  target.dispatchEvent(press);

  return press.defaultPrevented;
};

const keyOf = (code: string): string =>
  code.startsWith("Digit") ? code.slice(5) : code.startsWith("Bracket") ? "]" : code === "Period" ? "." : code.startsWith("Arrow") ? code : code === "Comma" ? "," : code === "Backspace" ? code : code === "Backslash" ? "\\" : code === "Slash" ? "/" : code === "Enter" ? code : code.slice(3).toLowerCase();

const MODS = [
  {},
  { metaKey: true },
  { metaKey: true, shiftKey: true },
  { ctrlKey: true, metaKey: true },
  { ctrlKey: true },
  { altKey: true },
  { ctrlKey: true, shiftKey: true },
  { altKey: true, shiftKey: true },
];

// `⌘N` selects the new Agent, which ends what Forward would reopen (U5242c), so the sweep presses it last.
const CODES = [..."ABCDEFGHIJKLMOPQRSTUVWXYZ"].map((letter) => `Key${letter}`).concat([..."0123456789"].map((digit) => `Digit${digit}`), ["BracketLeft", "BracketRight", "Period", "Comma", "Backspace", "Backslash", "Slash", "KeyN"]);

/** Every modified press that something in the webview binds, by `preventDefault`, from a Rail row outside any Terminal. */
const MODAL_PRESSES = ["meta+shift+KeyF", "meta+shift+KeyM", "meta+shift+KeyP", "alt+meta+KeyT"];

const boundPresses = async (from: Element, modSets: readonly KeyboardEventInit[] = MODS, codes: string[] = CODES, skip: readonly string[] = []): Promise<string[]> => {
  const bound: string[] = [];

  for (const mods of modSets) {
    for (const code of codes) {
      if (Object.keys(mods).length === 0) continue;

      const key = keyOf(code);
      const press = new KeyboardEvent("keydown", { key, code, bubbles: true, cancelable: true, ...mods });

      if (skip.includes(pressOf(press))) continue;

      from.dispatchEvent(press);
      // `⌘K` arms the leader, which would take every later probe.
      endLeader();
      flush();

      // Only dismiss prompts opened by the sweep; Escape beneath Help would close Help itself.
      if (!help()) {
        // `⌘/` opens the Ask bar, which would swallow every later probe.
        document.querySelector(".ask-input")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));

        // The dialog acknowledges the controlled opening before the sweep can dismiss its field.
        if (press.defaultPrevented && code === "KeyT" && mods.metaKey && mods.altKey) {
          await waitFor(() => expect(document.querySelector(".capture-field")).not.toBeNull());
        }

        // `⌥⌘T` opens the capture field, a modal layer that would take every later probe.
        document.querySelector(".capture-field")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));

        // U3799's App view must close before the next scope probe, preserving its original focus.
        document.querySelector('.settings-view[aria-label="Settings"]')?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));

        // `⇧⌘M` opens the Mode dialog, a modal layer that would take every later probe.
        if (press.defaultPrevented && code === "KeyM" && mods.metaKey && mods.shiftKey) {
          // No spawn capacity (an earlier probe's create in flight) binds the key and opens nothing.
          await waitFor(() => expect(document.querySelector(".mode-prompt-dialog")).not.toBeNull(), { timeout: 5000 }).then(async () => {
            document.querySelector(".mode-prompt-dialog")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
            await waitFor(() => expect(document.querySelector(".mode-prompt-dialog")).toBeNull());
          }, () => undefined);
        }

        // `⇧⌘N` opens the spawn prompt, which would stop `⌘K` from opening the switcher.
        document.querySelector(".spawn-prompt-field:not([readonly])")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));

        // `⇧⌘F` opens the Feedback form, a modal layer that would take every later probe.
        if (press.defaultPrevented && code === "KeyF" && mods.metaKey && mods.shiftKey) {
          await waitFor(() => expect(screen.queryByRole("dialog", { name: feedbackCopy.title })).not.toBeNull(), { timeout: 1000 });
          fireEvent.click(within(screen.getByRole("dialog", { name: feedbackCopy.title })).getByRole("button", { name: feedbackCopy.close }));
          await waitFor(() => expect(screen.queryByRole("dialog", { name: feedbackCopy.title })).toBeNull());
        }

        // `⇧⌘P` opens the Switcher, a modal layer that would take every later probe.
        if (press.defaultPrevented && code === "KeyP" && mods.metaKey && mods.shiftKey) {
          await screen.findByRole("combobox");
          document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
          await waitFor(() => expect(screen.queryByRole("combobox")).toBeNull());
        }
      }

      if (press.defaultPrevented) bound.push(pressOf(press));
    }
  }

  return bound;
};

describe("u54 keyboard help", () => {
  // U2241's rendered-list proof is u5919c_help_keeps_commands_removed_from_project;
  // u480_u54_help_stays_in_step_with_the_chords_bound_in_the_webview and u2241_no_other_chord_is_taken_at_app_scope retain the binding boundary.
  it("u5919c_help_keeps_commands_removed_from_project", async () => {
    await open();
    rowOf("a").focus();

    expect(question(rowOf("a"))).toBe(true);

    await waitFor(() => expect(help()).not.toBeNull());
    const panel = help();

    expect(panel).not.toBeNull();

    const shown = [...panel!.querySelectorAll(".key-chips")].map(chip => chip.textContent);

    // U5919c: Help keeps the full inventory, independently of Project membership.
    for (const row of CHORD_ROWS.filter(row => !row.inFirstRun && row.name !== "terminal.find")) {
      expect(shown, row.name).toContain(row.keys);
    }

    for (const row of LEADER_ROWS) expect(shown, row.name).toContain(`⌘K ${row.keys}`);

    expect(within(panel!).queryByText(/Choose folder/)).toBeNull();
    await waitFor(() => expect(document.activeElement).toBe(panel));
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });

    await waitFor(() => expect(help()).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(rowOf("a")));
  });

  it("u7276c_the_chords_are_in_the_shortcut_list", async () => {
    await open();
    rowOf("a").focus();
    question(rowOf("a"));
    await waitFor(() => expect(help()).not.toBeNull());

    const shown = [...help()!.querySelectorAll(".key-chips")].map(chip => chip.textContent);

    for (const keys of ["⌥↑", "⌥↓", "⌥→", "⌥←"]) expect(shown).toContain(keys);
  });

  it("u54_question_mark_again_closes_help", async () => {
    await open();
    rowOf("a").focus();
    question(rowOf("a"));
    await waitFor(() => expect(help()).not.toBeNull());
    question(document.activeElement!);

    await waitFor(() => expect(help()).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(rowOf("a")));


  });

  it("u54_question_mark_in_a_terminal_or_text_field_opens_nothing", async () => {
    await open();
    fireEvent.click(rowOf("a"));
    await waitFor(() => expect(document.querySelector(".pane-screen textarea")).not.toBeNull());

    expect(question(document.querySelector(".pane-screen textarea")!)).toBe(false);
    // U4324b now proves body/first-run Help; U4324a supersedes the old nowhere exclusion.
    expect(help()).toBeNull();
  });

  it("u54_while_open_the_listed_chords_do_nothing_and_the_rail_does_not_reorder", async () => {
    const app = await open();
    // The selected Terminal attaches, then asks for its screen; the calls to compare start after that.
    await waitFor(() => expect(app.calls.some(call => call.method === "terminal.snapshot")).toBe(true));
    await waitFor(() => expect(app.calls.some(call => call.method === "deliverable.list")).toBe(true));
    const calls = [...app.calls];

    rowOf("a").focus();
    question(rowOf("a"));
    await waitFor(() => expect(help()).not.toBeNull());

    await waitFor(() => expect(document.activeElement).toBe(help()));
    expect(await boundPresses(document.activeElement!)).toEqual([]);
    expect(app.calls).toEqual(calls);
    expect(help()).not.toBeNull();
  });

  const openInTeam = async () => {
    await open("Saved Mode prompt");
    fireEvent.click(rowOf("team"));
    await waitFor(() => expect(document.querySelector('.rail-actions [aria-label="Create"]')).not.toBeNull());
    // The map chunk loads on idle; in by the sweep, ⇧⌘G mounts the map in place, as on the Mac.
    loadChunksOnIdle(run => run());
    await waitFor(() => expect(chunkImports()["map.project"]).toBeGreaterThan(0));
    await new Promise(resolve => setTimeout(resolve, 50));
  };

  it("u480_u54_help_stays_in_step_with_the_chords_bound_in_the_webview", async () => {
    await openInTeam();

    const listed = CHORD_ROWS.filter((chord) => !chord.inFirstRun && !chord.inRail && !chord.inTerminals && !chord.inShelf && !chord.ownsEscape && !chord.inEditor).flatMap((chord) => chord.presses).sort();
    // Arrow keys are probed for `⌘` alone: the Terminal tabs bind them with other modifiers too (U2230).
    const outsideTerminal = document.querySelector<HTMLElement>(".rail-tree")!;
    outsideTerminal.focus();
    const bound = [...new Set([...(await boundPresses(outsideTerminal, MODS, CODES, MODAL_PRESSES)), ...(await boundPresses(outsideTerminal, [{ metaKey: true }], ["ArrowUp", "ArrowDown"])), ...(await boundPresses(outsideTerminal, [{ altKey: true, metaKey: true }], ["KeyN"]))])].sort();

    expect(bound).toEqual(listed.filter((press) => !MODAL_PRESSES.includes(press)));
  });

  it("u480_u54_help_stays_in_step_with_the_modal_chords_bound_in_the_webview", async () => {
    await openInTeam();

    const listed = CHORD_ROWS.filter((chord) => !chord.inFirstRun && !chord.inRail && !chord.inTerminals && !chord.inShelf && !chord.ownsEscape && !chord.inEditor).flatMap((chord) => chord.presses).filter((press) => MODAL_PRESSES.includes(press)).sort();
    const outsideTerminal = document.querySelector<HTMLElement>(".rail-tree")!;
    outsideTerminal.focus();
    const bound = [...(await boundPresses(outsideTerminal, [{ metaKey: true, shiftKey: true }], ["KeyF", "KeyM", "KeyP"])), ...(await boundPresses(outsideTerminal, [{ altKey: true, metaKey: true }], ["KeyT"]))].sort();

    expect(bound).toEqual(listed);
  });

  it("u480_u54_rail_chords_complete_the_help_inventory", async () => {
    await openInTeam();

    const listed = CHORD_ROWS.filter((chord) => !chord.inFirstRun && !chord.inRail && !chord.inTerminals && !chord.inShelf && !chord.ownsEscape && !chord.inEditor).flatMap((chord) => chord.presses).sort();

    const row = rowOf("team");

    // The tree types ahead on ⌥ and a letter, which a Mac makes into another character and Help lists as no chord (U520); ⌥1 to ⌥9 bind from the Terminal's probe above.
    // ⌘A is the tree's select-all, which one selected row makes no chord either.
    const railPresses = await boundPresses(row, MODS.filter((mods) => !("altKey" in mods)), CODES.filter((code) => code !== "KeyA" && code !== "BracketRight"));

    // A Rail chord binds while focus is in the Rail, and ⌘2 above moved it to the pane.
    const railOnly: string[] = [];

    for (const code of ["Backspace"]) {
      row.focus();
      railOnly.push(...(await boundPresses(row, [{ metaKey: true }], [code])));
    }

    // U4547d: unmodified R binds only on a focused Mode row.
    const mode = rowOf("lead");
    mode.focus();
    const restart = new KeyboardEvent("keydown", { key: "r", code: "KeyR", bubbles: true, cancelable: true });
    mode.dispatchEvent(restart);

    if (restart.defaultPrevented) railOnly.push(pressOf(restart));

    // U4547e: unmodified M binds only on a focused root Agent with a destination.
    const free = rowOf("i");
    free.focus();
    const move = new KeyboardEvent("keydown", { key: "m", code: "KeyM", bubbles: true, cancelable: true });
    free.dispatchEvent(move);

    if (move.defaultPrevented) railOnly.push(pressOf(move));
    const picker = await screen.findByRole("combobox");
    fireEvent.keyDown(picker, { key: "Escape", code: "Escape" });
    await waitFor(() => expect(document.activeElement).toBe(free));

    row.focus();
    const rename = new KeyboardEvent("keydown", { key: "F2", code: "F2", bubbles: true, cancelable: true });
    row.dispatchEvent(rename);
    await screen.findByRole("textbox", { name: "Name" });

    if (rename.defaultPrevented) railOnly.push(pressOf(rename));
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Name" }), { key: "Escape", code: "Escape" });

    const forwardBinds = () => {
      for (const init of [{ key: ",", code: "Comma" }, { key: "[", code: "BracketLeft" }]) {
        row.dispatchEvent(new KeyboardEvent("keydown", { ...init, metaKey: true, bubbles: true, cancelable: true }));
        flush();
      }

      const forward = new KeyboardEvent("keydown", { key: "]", code: "BracketRight", metaKey: true, bubbles: true, cancelable: true });

      row.dispatchEvent(forward);

      if (forward.defaultPrevented) railOnly.push(pressOf(forward));

      return forward.defaultPrevented;
    };

    await waitFor(() => expect(forwardBinds()).toBe(true));
    const railBound = [...new Set([...railPresses, ...railOnly])].sort();
    expect([...new Set([...listed, ...railBound])].sort()).toEqual(CHORD_ROWS.filter((chord) => !chord.inFirstRun && !chord.inTerminals && !chord.inShelf && !chord.ownsEscape && !chord.inEditor).flatMap((chord) => chord.presses).sort());
  });

});
