import { afterEach, beforeEach, expect, it, vi } from "vitest";
import QUESTIONS from "../../../../crates/terminal/tests/fixtures/oe8_answers.json";
import { createXtermEmulators } from "./emulator";
import { schemeOf } from "./scheme";
import { terminalThemeFor } from "./theme";

type Answer = { ask: string; today: string; copies: string[] };

const connect = () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } });

const answers: Answer[] = QUESTIONS.map(({ ask, today, copies = [] }) => ({ ask, today, copies }));

beforeEach(() => {
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));
});

afterEach(() => { vi.unstubAllGlobals(); });

it("oe8_the_emulator_answers_as_the_table_of_questions_says", async () => {
  const copies: string[] = [];
  const replies: string[] = [];

  const emulator = createXtermEmulators(undefined, connect)("t-answers", async (text) => { copies.push(text); });

  const element = document.body.appendChild(document.createElement("div"));

  emulator.onInput(bytes => replies.push(new TextDecoder().decode(bytes)));
  emulator.show(element);

  const write = (text: string) => new Promise<void>(resolve => emulator.write(new TextEncoder().encode(text), resolve));
  const heard: Answer[] = [];

  for (const { ask } of answers) {
    await write(`\x1bc${ask}`);
    heard.push({ ask, today: replies.splice(0).join(""), copies: copies.splice(0) });
  }

  emulator.dispose();
  element.remove();
  expect(heard).toEqual(answers);
});

it("oe8_the_daemon_is_told_the_colours_the_emulator_answers", async () => {
  const theme = terminalThemeFor();
  const told = schemeOf(false, theme);
  let replies = "";
  const element = document.body.appendChild(document.createElement("div"));
  const emulator = createXtermEmulators(undefined, connect)("t-colours");

  emulator.show(element);
  emulator.onInput(bytes => { replies += new TextDecoder().decode(bytes); });
  const asked = told.palette.map((_, index) => `\x1b]4;${index};?\x07`).join("");

  await new Promise<void>(resolve => emulator.write(new TextEncoder().encode(`${asked}\x1b]12;?\x07`), resolve));
  emulator.dispose();
  element.remove();

  const answered = [...replies.matchAll(/rgb:(..)..\/(..)..\/(..)/g)].map(([, red, green, blue]) => `#${red}${green}${blue}`);

  expect(answered).toEqual([...told.palette, told.cursor]);
});
