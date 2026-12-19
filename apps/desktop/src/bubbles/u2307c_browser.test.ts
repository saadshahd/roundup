import { afterAll, beforeAll, expect, it } from "vitest";
import type { ChromePage } from "../testing/chromePage";
import { openBubblePage, showBubble } from "../testing/u2307Browser";

let page: ChromePage;

beforeAll(async () => { page = await openBubblePage(); }, 90_000);

afterAll(async () => { await page?.close(); });

const read = `() => {
  const buttons = [...document.querySelectorAll('.bubble:not([hidden]) .bubble-header button')];
  return { order: buttons.map((b) => b.getAttribute('aria-label')) };
}`;

type Bar = { order: string[] };

it("u2307c_the_bar_has_minimise_maximise_and_close_controls", async () => {
  for (const scheme of ["light", "dark"] as const) {
    await showBubble(page, scheme);

    const bar = await page.call<Bar>(read);

    expect(bar.order, scheme).toEqual(["Minimise", "Maximise", "Close"]);
  }
}, 60_000);
