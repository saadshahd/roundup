import { expect, it } from "vitest";
import { createXtermEmulators } from "./emulator";

const ESC = "\x1b";

const open = () => {
  const emulator = createXtermEmulators(undefined, () => ({
    activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; },
  }))("t-replies");

  const replies: string[] = [];

  emulator.onInput(bytes => replies.push(new TextDecoder().decode(bytes)));

  const write = (text: string) => new Promise<void>(resolve => emulator.write(new TextEncoder().encode(text), resolve));
  const settle = () => new Promise(resolve => setTimeout(resolve, 100));

  return { write, replies, settle };
};

const asked = async (query: string) => {
  const { write, replies, settle } = open();

  await write(query);
  await settle();

  return replies;
};

const mode = (code: number, set: string) => `${ESC}[?${code}${set}`;

const report = (code: number, state: number) => `${ESC}[?${code};${state}$y`;

it.each([
  ["xtversion", `${ESC}[>q`],
  ["da1", `${ESC}[c`],
  ["osc_11", `${ESC}]11;?${ESC}\\`],
  ["osc_7501", `${ESC}]7501;?${ESC}\\`],
  ["csi_16_t", `${ESC}[16t`],
  ["kitty_keyboard", `${ESC}[?u`],
  ["kitty_graphics", `${ESC}_Gi=1,s=1,v=1,a=q,t=d,f=24;AAAA${ESC}\\`],
])("u6146_%s_reply_matches_the_emulator", async (_name, query) => {
  expect(await asked(query)).toEqual([]);
});

it.each([2026, 1016])("u6146_decrpm_%i_reply_matches_the_emulator", async (code) => {
  const { write, replies, settle } = open();

  await write(`${ESC}[?${code}$p`);
  await write(mode(code, "h"));
  await write(`${ESC}[?${code}$p`);
  await write(mode(code, "l"));
  await write(`${ESC}[?${code}$p`);
  await settle();
  expect(replies).toEqual([report(code, 2), report(code, 1), report(code, 2)]);
});
