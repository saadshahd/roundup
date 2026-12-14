import { cleanup } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { openTabs } from "../header/stripFixture";
import { agent } from "../testing/nodes";
import { CHORDS, pressOf, CHORD_ROWS } from "./chords";
import { endLeader } from "./registry";

afterEach(cleanup);

const KEPT = ["meta+KeyN", "meta+shift+KeyN", "alt+meta+KeyN", "meta+shift+KeyM", "meta+KeyT", "meta+shift+KeyT", "meta+KeyK", "meta+shift+KeyP", "meta+shift+KeyF", "ctrl+meta+KeyJ", "meta+shift+KeyJ", "alt+meta+KeyT", "meta+shift+Backspace", "meta+shift+KeyG", "meta+KeyS", "meta+Slash", "meta+KeyZ", "meta+shift+KeyZ", "meta+Comma"];

/** The Terminal's own `⌘C`, `⌘V`, `⌘=`, `⌘-` and `⌘0` act in the Terminal screen (U101, U102), not at App scope. */
const TERMINALS_OWN = ["meta+KeyC", "meta+KeyV", "meta+Equal", "meta+Minus", "meta+Digit0", "meta+shift+Equal"];

const CODES = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"].map((letter) => `Key${letter}`)
  .concat([..."0123456789"].map((digit) => `Digit${digit}`), ["BracketLeft", "BracketRight", "Period", "Comma", "Backslash", "Slash", "Semicolon", "Quote", "Minus", "Equal", "Backquote", "Space"]);

const MODS: KeyboardEventInit[] = [{ ctrlKey: true }, { altKey: true }, { metaKey: true }, { ctrlKey: true, shiftKey: true }, { altKey: true, shiftKey: true }, { metaKey: true, shiftKey: true },
  { ctrlKey: true, altKey: true }, { ctrlKey: true, metaKey: true }, { altKey: true, metaKey: true }];

it("u2241_no_other_chord_is_taken_at_app_scope", async () => {
  expect(CHORD_ROWS.filter(row => !row.inFirstRun && !row.inRail && !row.inTerminals && !row.inShelf && !row.ownsEscape && !row.inEditor).flatMap(row => row.presses)).toEqual(KEPT);
  await openTabs({ api: [agent("a1", "idle", "x")] });

  const terminal = document.body.appendChild(document.createElement("textarea"));
  const reached: string[] = [];

  terminal.className = "xterm-helper-textarea";
  terminal.addEventListener("keydown", (press) => reached.push(pressOf(press)));
  terminal.focus();

  const sent: string[] = [];
  const taken: string[] = [];

  for (const mods of MODS) {
    for (const code of CODES) {
      const press = new KeyboardEvent("keydown", { code, key: code.replace(/^(Key|Digit)/, "").toLowerCase(), bubbles: true, cancelable: true, ...mods });
      const name = pressOf(press);

      // U3787a: Terminal undo stays native. U4464: ⌘O reaches the Terminal while a Project is open.
      if ((KEPT.includes(name) && name !== "meta+KeyZ" && name !== "meta+shift+KeyZ") || TERMINALS_OWN.includes(name)) continue;

      sent.push(name);
      terminal.dispatchEvent(press);
      endLeader();

      if (press.defaultPrevented) taken.push(name);
    }
  }

  expect(taken).toEqual([]);
  expect(reached).toEqual(sent);
  terminal.remove();
});

/** U6171c: the Terminal's editing presses (U2242) are never App chords. */
it("u6171c_no_terminal_scoped_chord_equals_a_terminal_editing_press", () => {
  const editing = ["meta+Backspace", "meta+ArrowLeft", "meta+ArrowRight", "alt+Backspace", "alt+ArrowLeft", "alt+ArrowRight"];
  const bound = CHORD_ROWS.filter(row => !row.inRail && !row.inShelf && !row.inEditor && !row.inTriage && !row.inFirstRun).flatMap(row => row.presses);

  expect(bound.filter(press => editing.includes(press))).toEqual([]);
});
