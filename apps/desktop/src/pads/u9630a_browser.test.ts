import { expect, it } from "vitest";
import { browser, read, wait } from "../ui/tabsBrowser";
import { opened, openPad, source } from "./u5561aBrowser";

const text = `${source}\n\n# Plan\n\nBody.\n\n---\n\n\`\`\`ts\nconst a = 1;\n\`\`\`\n\n| A | B |\n| --- | --- |\n| 1 | 2 |`;

const blocks = ["details[data-pad-agents]", "details[data-pad-heading]", "hr", "[data-language]", "table"];

it("u9630a_a_selected_block_paints_no_fill_and_does_not_move", { retry: 0, timeout: 90_000 }, async () => {
  await opened("/harness.html?seed=tree-40");
  await wait("!!window.__fake && !!document.querySelector('#shelf-tab-pads')");
  await read(`window.__fake.app.rpc('pad.write', ${JSON.stringify({ name: "pad-3", text })})`);

  if (await read("document.querySelector('#shelf-tab-pads').getAttribute('aria-expanded') !== 'true'")) await browser("click", "#shelf-tab-pads");
  await openPad("!!document.querySelector('details[data-pad-agents] summary')");

  const reports = await read<{ selector: string; found: boolean; same: boolean; ring: string; plain: string; siblingSame: boolean }[]>(`(() => {
    const paint = el => { const all = [el, ...el.querySelectorAll('*')]; return all.map(e => { const s = getComputedStyle(e); return [s.backgroundColor, s.backgroundImage]; }); };
    const box = el => { const r = el?.getBoundingClientRect(); return r && [r.x, r.y, r.width, r.height]; };
    return ${JSON.stringify(blocks)}.map(selector => {
      const el = document.querySelector('.ProseMirror ' + selector);
      if (!el) return { selector, found: false };
      const next = el.nextElementSibling;
      const ink = e => { const s = getComputedStyle(e); return s.color + '|' + s.borderTopColor + '|' + getComputedStyle(e, '::after').backgroundColor; };
      const plain = ink(el);
      const before = { paint: paint(el), box: box(el) };
      const nextBefore = box(next);
      el.classList.add('ProseMirror-selectednode');
      const after = { paint: paint(el), box: box(el) };
      const ring = ink(el);
      const nextAfter = box(next);
      el.classList.remove('ProseMirror-selectednode');
      return { selector, found: true, plain, same: JSON.stringify(after) === JSON.stringify(before), ring, siblingSame: JSON.stringify(nextAfter) === JSON.stringify(nextBefore) };
    });
  })()`);

  const failures = reports.flatMap(report => [
    ...(report.found ? [] : ["missing"]),
    ...(report.same ? [] : ["paint or box changed"]),
    ...(report.siblingSame ? [] : ["sibling moved"]),
    ...(report.ring === report.plain ? ["no cue"] : []),
  ].map(failure => `${report.selector}: ${failure}`));

  // U9630a explicitly commissions this one painting guard (#9630).
  // oxlint-disable-next-line anti-slop/no-new-web-assertions
  expect(failures).toEqual([]);
});
