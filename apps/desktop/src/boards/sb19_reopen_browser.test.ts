import { expect, it } from "vitest";
import { browser, read, url, wait } from "../ui/tabsBrowser";
import { SB19_BOX as BOX } from "./sb19Box";

const settled =
  "(() => { const frame = document.querySelector('.board-frame'); return frame && frame.style.getPropertyValue('--board-progress') === '1' && Boolean(document.querySelector('.board-centre[data-open=\"true\"] .excalidraw canvas.interactive')); })()";

const shut = "document.querySelector('.board-centre').dataset.open === 'false' && !document.querySelector('.board-centre .excalidraw')";

const clickBox = async () => {
  const host = await read<{ left: number; top: number }>(
    "(() => { const box = document.querySelector('[data-board-host]').getBoundingClientRect(); return { left: box.left, top: box.top }; })()",
  );

  await browser(
    "mouse",
    "move",
    String(Math.round(host.left + BOX.x + BOX.width / 2)),
    String(Math.round(host.top + BOX.y + BOX.height / 2)),
  );
  await browser("mouse", "down");
  await browser("mouse", "up");
};

const selected = () =>
  read<boolean>(
    "Boolean(document.querySelector('.board-dock .selection-actions'))",
  );

it("sb19_a_click_on_a_reopened_board_selects_the_shape_under_the_pointer", async () => {
  await browser("set", "viewport", "1280", "800");
  await browser("open", url("/src/boards/sb19.html"));
  await wait("document.getElementById('root').dataset.ready === 'true'");
  await wait("Boolean(document.querySelector('.board-tab'))");

  await browser("click", ".board-tab");
  await wait(settled);
  await clickBox();
  await expect.poll(selected, { timeout: 5_000 }).toBe(true);

  await browser("click", ".board-lip");
  await wait(shut);

  await browser("click", ".board-tab");
  await wait(settled);
  await clickBox();
  await expect.poll(selected, { timeout: 5_000 }).toBe(true);
}, 120_000);
