import { expect, it } from "vitest";
import { browser, read, wait } from "../ui/tabsBrowser";
import { capture, fresh, load, newer, richPadInitialization } from "./u3756Browser";

it("u3756d_initial_and_explicit_terminal_focus_still_work", async () => {
  await load();
  await read(`window.arrive()`);
  await wait(`!!document.activeElement?.closest('.pane-screen')`);
  await browser("keyboard", "type", "initial");
  await wait(`window.__fake.app.calls.some(c => c.method === 'terminal.write')`);
  expect(await read(`window.__fake.app.calls.filter(c => c.method === 'terminal.write').map(c => atob(c.params.data)).join('')`)).toBe("initial");
  await capture("U3756d", "initial");
  await newer("bubble");
  await read(`window.originalRow = document.querySelector('.rail-row[data-selected]')`);
  await browser("focus", `.rail-row[data-id="${await read<string>("window.originalRow.dataset.id")}"]`);
  await browser("press", "Enter");
  await wait(`!!document.activeElement?.closest('.pane-screen')`);
  await browser("keyboard", "type", "selected");
  await wait(`window.__fake.app.calls.filter(c => c.method === 'terminal.write').map(c => atob(c.params.data)).join('') === 'initialselected'`);
  expect(await read(`window.__fake.app.calls.filter(c => c.method === 'terminal.write').map(c => atob(c.params.data)).join('')`)).toBe("initialselected");
  await capture("U3756d", "explicit");
}, 90_000);

it("u3756d_rich_pad_initialization_focuses", () => richPadInitialization(false), 90_000);

it("u3756d_explicit_supervisor_start_owns_its_initial_terminal_focus", async () => {
  await fresh("door-stopped");
  await wait(`!!document.querySelector('.pane-action')`);
  await read(`document.querySelector('.pane-action').click()`);
  await wait(`!!document.activeElement?.closest('.pane-screen .xterm')`);
  await browser("keyboard", "type", "start");
  await wait(`window.__fake.app.calls.filter(c => c.method === 'terminal.write').map(c => atob(c.params.data)).join('') === 'start'`);
  expect(await read(`new Set(window.__fake.app.calls.filter(c => c.method === 'terminal.write').map(c => c.params.id)).size`)).toBe(1);
}, 90_000);
