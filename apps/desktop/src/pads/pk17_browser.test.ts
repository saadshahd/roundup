import { expect, it } from "vitest";
import { browser, read, url, wait } from "../ui/tabsBrowser";

const open = async () => {
  await browser("set", "viewport", "1512", "950");
  await browser("set", "media", "dark");
  await browser("open", url("/src/pads/pk17.html"));
  await wait("document.querySelector('#root').dataset.ready === 'true'");
};

it("pk17_each_caption_box_is_under_two_lines_tall_at_the_cell_width", { retry: 0, timeout: 90_000 }, async () => {
  await open();

  const boxes = await read<{ height: number; line: number }[]>(
    "[...document.querySelectorAll('.pick-caption')].map(caption => ({ height: caption.getBoundingClientRect().height, line: parseFloat(getComputedStyle(caption).fontSize) * 1.5 }))",
  );

  // oxlint-disable-next-line anti-slop/no-new-web-assertions
  expect(boxes).toHaveLength(3);

  for (const box of boxes) {
    // oxlint-disable-next-line anti-slop/no-new-web-assertions
    expect(box.height).toBeLessThan(box.line * 2);
  }
});

it("pk17_no_caption_cell_is_narrower_than_its_table", { retry: 0, timeout: 90_000 }, async () => {
  await open();

  const widths = await read<{ cell: number; table: number }[]>(
    "[...document.querySelectorAll('.pick-option')].map(cell => ({ cell: cell.getBoundingClientRect().width, table: cell.querySelector('.pick-table').getBoundingClientRect().width }))",
  );

  // oxlint-disable-next-line anti-slop/no-new-web-assertions
  expect(widths).toHaveLength(3);

  for (const width of widths) {
    // oxlint-disable-next-line anti-slop/no-new-web-assertions
    expect(width.cell).toBeGreaterThanOrEqual(width.table);
  }
});
