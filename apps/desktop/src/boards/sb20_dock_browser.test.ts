import { expect, it } from "vitest";
import { browser, read, url, wait } from "../ui/tabsBrowser";
import { SB19_BOX as BOX } from "./sb19Box";

const settled =
  "(() => { const frame = document.querySelector('.board-frame'); return frame && frame.style.getPropertyValue('--board-progress') === '1' && Boolean(document.querySelector('.board-centre[data-open=\"true\"] .excalidraw canvas.interactive')); })()";

const press = async (x: number, y: number) => {
  await browser("mouse", "move", String(Math.round(x)), String(Math.round(y)));
  await browser("mouse", "down");
  await browser("mouse", "up");
};

const pressButton = async (name: string) => {
  const at = await read<{ x: number; y: number }>(
    `(() => { const button = [...document.querySelectorAll('.selection-actions button')].find(each => each.textContent.trim() === ${JSON.stringify(name)}); const box = button.getBoundingClientRect(); return { x: box.left + box.width / 2, y: box.top + box.height / 2 }; })()`,
  );

  await press(at.x, at.y);
};

const shown = (selector: string) => () =>
  read<boolean>(`Boolean(document.querySelector(${JSON.stringify(selector)}))`);

it("sb20_a_press_on_note_or_polish_acts_on_the_selection", async () => {
  await browser("set", "viewport", "1280", "800");
  await browser("open", url("/src/boards/sb19.html"));
  await wait("document.getElementById('root').dataset.ready === 'true'");
  await browser("click", ".board-tab");
  await wait(settled);

  const host = await read<{ left: number; top: number; bottom: number }>(
    "(() => { const box = document.querySelector('[data-board-host]').getBoundingClientRect(); return { left: box.left, top: box.top, bottom: box.bottom }; })()",
  );

  await press(host.left + BOX.x + BOX.width / 2, host.top + BOX.y + BOX.height / 2);
  await expect.poll(shown(".selection-actions"), { timeout: 5_000 }).toBe(true);

  await pressButton("Note");
  await expect.poll(shown(".note-editor"), { timeout: 5_000 }).toBe(true);

  await browser("press", "Escape");
  await expect.poll(shown(".selection-actions"), { timeout: 5_000 }).toBe(true);

  await pressButton("Polish");
  await expect.poll(() => read<string>("document.querySelector('[data-board-status]')?.textContent ?? ''"), { timeout: 5_000 }).not.toBe("");

  await press(host.left + BOX.x + BOX.width / 2, host.bottom - 200);
  await expect.poll(shown(".selection-actions"), { timeout: 5_000 }).toBe(false);
}, 120_000);
