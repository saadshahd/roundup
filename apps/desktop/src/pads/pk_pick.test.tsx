import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { mountAskBar, input, press } from "../ask/askFixture";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ToastHost } from "../testing/toastHost";
import PadRichEditor from "./PadRichEditor";
import type { PadEditorHandle } from "./PadRichEditor";
import type { MermaidApi } from "./mermaidBlock";
import { bundledRenderers, useRenderers } from "./visualKinds";
import { mountPick, readPick } from "./pickBlock";
import { copy } from "./copy";
import { AskBar } from "../ask/AskBar";
import type { RailNode } from "@contracts/agent/RailNode";
import { agent, workstream } from "../testing/nodes";
import { message } from "../testing/centreFixture";
import { padRow } from "../testing/rowPatchRig";
import { Walk } from "./Walk";
import { walkStorage } from "./walkStorage";

Range.prototype.getClientRects ??= () => document.body.getClientRects();

Range.prototype.getBoundingClientRect ??= () => new DOMRect();

const fake: MermaidApi = {
  initialize: () => {},
  parse: async () => {},
  render: async (_id, text) => ({ svg: `<svg data-source="${text.length}"><text>drawn</text></svg>` }),
};

beforeEach(() => {
  useRenderers({ ...bundledRenderers, mermaid: async () => fake });
});

afterEach(() => {
  cleanup();
  localStorage.clear();
  sessionStorage.clear();
  useRenderers(bundledRenderers);
});


const option = (caption: string, content: string) => `--- ${caption}\n${content}\n`;

const flow = "````mermaid\ngraph TD\nA-->B\n````";

const table = "| a | b |\n|---|---|\n| 1 | 2 |";

const code = "````ts\nconst x = 1;\n````";

const block = (agent: string | null, ...options: string[]) => `\`\`\`\`\`pick\n${agent ? `agent: ${agent}\n` : ""}${options.join("")}\`\`\`\`\`\n`;

const three = (agent: string | null = "docs") => block(agent, option("Flow", flow), option("Grid", table), option("Plain", code));

const mountPad = async (source: string, tree?: RailNode[], name = "Plan", home: string | null = null, pad = false) => {
  const mounted = await mountAskBar([], null, tree);

  mounted.app.handlers["message.send"] = (params) => message(1, { to: params.to, body: params.body });
  const writes = { change: 0, text: 0 };
  let editor: PadEditorHandle | undefined;

  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}>
    <PadRichEditor item="pad" label="Body" source={pad ? { name, home, pad: true } : { name, home }} text={`before\n\n${source}\nafter\n`} readonly={false} autofocus={false} onChange={() => { writes.change++; }} onText={() => { writes.text++; }} onBlur={() => {}} onReady={(ready) => { editor = ready; }} />
  </ConnectedProjectContext></ToastHost>);
  await waitFor(() => expect(editor).toBeDefined());

  if (!editor) throw new Error("no editor");
  await waitFor(() => expect(document.querySelector(".visual-pick")).not.toBeNull());

  return { ...mounted, writes, editor, source: `before\n\n${source}\nafter\n` };
};

const options = () => [...document.querySelectorAll<HTMLElement>(".pick-option")];

const at = (index: number) => {
  const found = options()[index];

  if (!found) throw new Error(`no option ${index}`);

  return found;
};

it("pk1_a_pick_block_draws_its_options_in_order_with_letters_and_captions", async () => {
  await mountPad(three());

  expect(options().map((each) => [each.querySelector(".pick-letter")?.textContent, each.querySelector(".pick-caption")?.textContent])).toEqual([["A", "Flow"], ["B", "Grid"], ["C", "Plain"]]);
  await waitFor(() => expect(options()[0]?.querySelector("svg")).not.toBeNull());
  expect(options()[1]?.querySelector("table.pick-table td")).not.toBeNull();
  expect(options()[2]?.querySelector("pre")).not.toBeNull();
  expect(document.querySelector("[role=tablist]")).toBeNull();
});

it("pk1_a_block_outside_2_to_6_options_shows_source_and_one_error", async () => {
  await mountPad(block("docs", option("Only", code)));

  expect(document.querySelectorAll(".visual-pick .visual-error")).toHaveLength(1);
  expect(document.querySelector(".pick-option")).toBeNull();
  expect(readPick("--- x\n")).toEqual({ error: expect.stringContaining("holds 1") });
  expect(readPick("--- a\nplain words\n--- b\n" + code)).toEqual({ error: expect.stringContaining("option A") });
  expect(readPick("--- \n" + code + "\n--- b\n" + code)).toEqual({ error: expect.stringContaining("option A has no caption") });
  expect(readPick("--- a\n|---|---|\n--- b\n" + code)).toEqual({ error: expect.stringContaining("option A") });
  expect(readPick(["a", "b", "c", "d", "e", "f", "g"].map((caption) => option(caption, code)).join(""))).toEqual({ error: expect.stringContaining("7") });
});

it("pk1_an_option_whose_renderer_fails_shows_its_source_and_one_alert", async () => {
  useRenderers({ ...bundledRenderers, mermaid: () => Promise.reject(new Error("chunk failed\nat load")) });
  await mountPad(three());

  await waitFor(() => expect(document.querySelectorAll(".visual-pick [role=alert]")).toHaveLength(1));
  expect(at(0).querySelector("[role=alert]")?.textContent).toBe(copy.notDrawn("chunk failed"));
  expect(at(0).querySelector("pre")).not.toBeNull();
});

it("pk1_agent_text_in_a_caption_runs_nothing", async () => {
  await mountPad(block("docs", option("<img src=x onerror=window.hit=1>", code), option("<script>window.hit=1</script>", code)));

  expect(document.querySelectorAll(".pick-caption")).toHaveLength(2);
  expect(document.querySelector(".visual-pick img, .visual-pick script")).toBeNull();
  expect("hit" in window).toBe(false);
});

it("pk1_selecting_writes_nothing_and_the_source_stays_byte_exact", async () => {
  const { writes, editor, source } = await mountPad(three());
  const before = editor.getText();

  fireEvent.click(at(1));
  fireEvent.keyDown(at(1), { key: "Escape" });

  expect(writes).toEqual({ change: 0, text: 0 });
  expect(editor.getText()).toBe(before);
  expect(before).toBe(source);
});

const sends = (app: { calls: { method: string; params: unknown }[] }) => app.calls.filter((call) => call.method === "message.send").map((call) => call.params);

const line = () => document.querySelector(".block-delivery")?.textContent ?? "";

const pickOption = (index: number) => {
  fireEvent.click(at(index));
};

it("pk10_a_pick_sends_one_note_to_the_named_door_with_the_exact_body_and_leaves_the_ask_bar_closed", async () => {
  const { app } = await mountPad(three());

  pickOption(2);
  await waitFor(() => expect(line()).not.toBe(""));
  expect(sends(app)).toEqual([{ to: "docs", kind: "note", body: "picked C “Plain” in pick 1 of “Plan”", replyTo: null }]);
  expect(input()).toBeNull();
});

const picks = (app: { calls: { method: string; params: unknown }[] }) => app.calls.filter((call) => call.method === "pad.pick").map((call) => call.params);

const picked = (name: string, ...doors: { id: string; name: string; error?: string }[]) => ({ pad: padRow(name, { picks: [] }), doors });

it("pk14_a_pick_calls_pad_pick_once_and_neither_message_send_nor_pad_need", async () => {
  const { app } = await mountPad(three(), undefined, "Plan", null, true);

  app.handlers["pad.pick"] = () => picked("Plan", { id: "docs", name: "docs" });
  pickOption(2);
  await waitFor(() => expect(line()).toBe(copy.pickSent(copy.pickLead("C", false), "docs")));
  expect(picks(app)).toEqual([{ name: "Plan", block: "pick 1", letter: "C", body: "picked C “Plain” in pick 1 of “Plan”" }]);
  expect(sends(app)).toEqual([]);
});

it("pk14_a_failed_pad_pick_shows_the_error_and_retry_calls_it_again", async () => {
  const { app } = await mountPad(three(), undefined, "Plan", null, true);
  let failing = true;

  app.handlers["pad.pick"] = () => {
    if (failing) throw new Error("daemon is down");

    return picked("Plan", { id: "docs", name: "docs" });
  };

  pickOption(2);
  await waitFor(() => expect(document.querySelector(".block-delivery button")).not.toBeNull());
  failing = false;
  fireEvent.click(document.querySelector<HTMLButtonElement>(".block-delivery button") ?? document.body);
  await waitFor(() => expect(picks(app)).toHaveLength(2));
  await waitFor(() => expect(document.querySelector(".block-delivery button")).toBeNull());
});

it("pk15_the_line_names_each_door_and_the_failure_of_one", async () => {
  const { app } = await mountPad(three(), undefined, "Plan", "ops", true);
  let failing = true;

  app.handlers["pad.pick"] = () => picked("Plan", { id: "docs", name: "docs" }, failing ? { id: "ops", name: "ops", error: "offline" } : { id: "ops", name: "ops" });

  pickOption(1);
  await waitFor(() => expect(line()).toContain(copy.notSent("ops: offline")));
  failing = false;
  fireEvent.click(document.querySelector<HTMLButtonElement>(".block-delivery button") ?? document.body);
  await waitFor(() => expect(picks(app)).toHaveLength(2));
  expect(picks(app)[1]).toEqual(expect.objectContaining({ only: ["ops"] }));
  await waitFor(() => expect(line()).toBe(copy.pickSent(copy.pickLead("B", false), "docs and ops")));
});

it("pk14_a_recorded_pick_draws_picked_after_the_pad_reopens", async () => {
  const mounted = await mountAskBar([], null, undefined);
  let editor: PadEditorHandle | undefined;

  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}>
    <PadRichEditor item="pad" label="Body" source={{ name: "Plan", home: null, pad: true, picks: [{ block: "pick 1", letter: "B" }] }} text={`before\n\n${three()}\nafter\n`} readonly={false} autofocus={false} onChange={() => {}} onText={() => {}} onBlur={() => {}} onReady={(ready) => { editor = ready; }} />
  </ConnectedProjectContext></ToastHost>);
  await waitFor(() => expect(editor).toBeDefined());
  await waitFor(() => expect(document.querySelector(".visual-pick")).not.toBeNull());
  expect(at(1).getAttribute("aria-pressed") ?? at(1).getAttribute("aria-checked")).toBe("true");
  expect(line()).toBe(copy.pickEarlier(copy.pickLead("B", false)));
  expect(copy.pickEarlier("Picked B")).toBe("✓ Picked B · earlier · click another option to change");
  expect(line()).not.toMatch(/sent/);
});

it("pk10_a_todo_pick_names_the_todo", async () => {
  const { app } = await mountPad(three(), undefined, "Fix the save toast");

  pickOption(0);
  await waitFor(() => expect(sends(app)).toEqual([expect.objectContaining({ to: "docs", body: "picked A “Flow” in pick 1 of “Fix the save toast”" })]));
});

it("pk10_a_block_with_no_agent_line_sends_to_the_pads_home_workstream", async () => {
  const { app } = await mountPad(three(null), undefined, "Plan", "ops");

  pickOption(1);
  await waitFor(() => expect(line()).not.toBe(""));
  expect(sends(app)).toEqual([expect.objectContaining({ to: "ops", body: "picked B “Grid” in pick 1 of “Plan”" })]);
  expect(input()).toBeNull();
});

it("pk10_a_root_pad_with_no_recipient_sends_nothing_and_says_so", async () => {
  const { app } = await mountPad(three("nobody"));

  pickOption(0);
  await waitFor(() => expect(line()).not.toBe(""));
  expect(sends(app)).toEqual([]);
  expect(input()).toBeNull();
});

it("pk10_a_failed_send_shows_the_error_and_retry_sends_again", async () => {
  const { app } = await mountPad(three());
  let failing = true;

  app.handlers["message.send"] = (params) => {
    if (failing) throw new Error("daemon is down");

    return message(1, { to: params.to, body: params.body });
  };

  pickOption(0);
  await waitFor(() => expect(document.querySelector(".block-delivery button")).not.toBeNull());
  failing = false;
  fireEvent.click(document.querySelector<HTMLButtonElement>(".block-delivery button") ?? document.body);
  await waitFor(() => expect(sends(app)).toHaveLength(2));
});

it("pk10_picking_again_sends_one_more_message", async () => {
  const { app } = await mountPad(three());

  pickOption(0);
  await waitFor(() => expect(sends(app)).toHaveLength(1));
  pickOption(1);
  await waitFor(() => expect(sends(app)).toHaveLength(2));
});

it("pk5_a_changed_block_shows_the_new_options_with_no_selection", async () => {
  const mounted = await mountPad(three());

  await waitFor(() => expect(sends(mounted.app)).toEqual([]));
  mounted.editor.setText(`before\n\n${block("docs", option("New A", code), option("New B", code))}\nafter\n`);
  await waitFor(() => expect(options().map((each) => each.querySelector(".pick-caption")?.textContent)).toEqual(["New A", "New B"]));
  expect(options().every((each) => each.getAttribute("aria-checked") === "false")).toBe(true);
});

it("pk6_a_pick_block_raises_no_toast_alert_or_badge", async () => {
  await mountPad(three());
  fireEvent.click(at(1));
  await waitFor(() => expect(line()).not.toBe(""));

  expect(document.querySelector("[role=alert]:not([data-ui-sdk-announcer]), [data-toast], .toast, [data-unseen]")).toBeNull();
});

it("pk6_a_resting_pick_block_starts_no_timer", async () => {
  vi.useFakeTimers();

  try {
    await mountPad(three());
    const before = vi.getTimerCount();

    vi.advanceTimersByTime(60_000);
    expect(vi.getTimerCount()).toBeLessThanOrEqual(before);
    expect(options().every((each) => each.getAttribute("aria-checked") === "false")).toBe(true);
  } finally {
    vi.useRealTimers();
  }
});

const drawing = (elements: number) => {
  const items = Array.from({ length: elements }, (_, at) => ({ type: "rectangle", id: `e${at}`, x: at, y: 0, width: 10, height: 10, label: { text: "x".repeat(300) } }));

  return `\`\`\`\`excalidraw\n${JSON.stringify({ type: "excalidraw", version: 2, elements: items })}\n\`\`\`\``;
};

const fakeCanvas = () => {
  useRenderers({
    ...bundledRenderers,
    canvas: async () => ({ Excalidraw: () => null, convertToExcalidrawElements: () => [], restoreElements: () => [], fromMermaid: async () => [], exportToSvg: async () => "<svg><text>drawn</text></svg>" }),
  });
};

it("pk8_two_drawing_options_draw_select_and_pick_whatever_their_size", async () => {
  fakeCanvas();
  const big = drawing(65);

  expect(big.length).toBeGreaterThan(22_000);
  const { app } = await mountPad(block("Sketching Skill For Structure", option("With the move", big), option("Without the move", drawing(1))), nested);
  expect(options().map((node) => node.textContent)).toEqual([expect.stringContaining("With the move"), expect.stringContaining("Without the move")]);
  fireEvent.click(at(0));
  fireEvent.click(at(0));
  await waitFor(() => expect(sends(app)).toEqual([expect.objectContaining({ to: "sk", body: "picked A “With the move” in pick 1 of “Plan”" })]));
});

it("pk8_a_pad_of_twelve_drawing_picks_draws_each_one", async () => {
  fakeCanvas();
  await mountPad(Array.from({ length: 12 }, () => block("docs", option("A1", drawing(3)), option("B1", drawing(5)))).join("\n"));
  await waitFor(() => expect(document.querySelectorAll(".visual-pick")).toHaveLength(12));
  expect(options()).toHaveLength(24);
});

const nested = [
  { ...workstream("root", { name: "Lead" }) },
  { ...agent("sk", "working", "busy", { parent: "root", name: "Sketching Skill For Structure" }) },
];

it("pk9_a_nested_door_is_named_by_its_rail_name", async () => {
  const { app } = await mountPad(block("Sketching Skill For Structure", option("A1", code), option("B1", code)), nested);

  pickOption(0);
  await waitFor(() => expect(sends(app)).toEqual([expect.objectContaining({ to: "sk", body: "picked A “A1” in pick 1 of “Plan”" })]));
});

it("pk9_the_name_ignores_case_and_surrounding_spaces", async () => {
  const { app } = await mountPad(block("  sketching skill for structure ", option("A1", code), option("B1", code)), nested);

  pickOption(1);
  await waitFor(() => expect(sends(app)).toEqual([expect.objectContaining({ to: "sk", body: "picked B “B1” in pick 1 of “Plan”" })]));
});

it("pk9_an_unknown_or_ambiguous_name_sends_nothing_without_a_home", async () => {
  const unknown = await mountPad(block("nobody", option("A1", code), option("B1", code)), nested);

  pickOption(0);
  await waitFor(() => expect(line()).not.toBe(""));
  expect(sends(unknown.app)).toEqual([]);
  cleanup();
  const twin = await mountPad(block("twin", option("A1", code), option("B1", code)), [workstream("t1", { name: "twin" }), agent("t2", "working", "busy", { parent: "t1", name: "Twin" })]);

  pickOption(0);
  await waitFor(() => expect(line()).not.toBe(""));
  expect(sends(twin.app)).toEqual([]);
});

it("pk11_two_blocks_offering_the_same_letter_send_bodies_that_name_each_block", async () => {
  const { app } = await mountPad(`${block("docs", option("Short", code), option("Long", code))}\n${block("docs", option("Tight", code), option("Loose", code))}`);

  pickOption(0);
  await waitFor(() => expect(sends(app)).toHaveLength(1));
  pickOption(2);
  await waitFor(() => expect(sends(app)).toHaveLength(2));
  expect(sends(app)).toEqual([
    expect.objectContaining({ body: "picked A “Short” in pick 1 of “Plan”" }),
    expect.objectContaining({ body: "picked A “Tight” in pick 2 of “Plan”" }),
  ]);
});

it("pk11_the_body_carries_the_caption_and_the_nearest_heading", async () => {
  const { app } = await mountPad(`# Top\n\n${block("docs", option("One", code), option("Two", code))}\n## Feedback Drafts\n\ntext\n\n${block("docs", option("Tight", code), option("Loose", code))}`);

  pickOption(3);
  await waitFor(() => expect(sends(app)).toHaveLength(1));
  expect(sends(app)[0]).toEqual(expect.objectContaining({ body: "picked B “Loose” in pick 2 under “Feedback Drafts” of “Plan”" }));
  pickOption(0);
  await waitFor(() => expect(sends(app)).toHaveLength(2));
  expect(sends(app)[1]).toEqual(expect.objectContaining({ body: "picked A “One” in pick 1 under “Top” of “Plan”" }));
});

it("pk11_a_block_under_no_heading_names_only_its_place", async () => {
  const { app } = await mountPad(three());

  pickOption(1);
  await waitFor(() => expect(sends(app)).toHaveLength(1));
  expect(sends(app)[0]).toEqual(expect.objectContaining({ body: "picked B “Grid” in pick 1 of “Plan”" }));
});

it("pk11_a_todo_pick_names_its_block_in_the_todos_body", async () => {
  const { app } = await mountPad(`## Options\n\n${three()}`, undefined, "Fix the save toast");

  pickOption(0);
  await waitFor(() => expect(sends(app)).toHaveLength(1));
  expect(sends(app)[0]).toEqual(expect.objectContaining({ body: "picked A “Flow” in pick 1 under “Options” of “Fix the save toast”" }));
});

const checked = () => options().map((each) => each.getAttribute("aria-checked"));

it("pk12_one_click_sends_one_note_and_marks_the_option", async () => {
  const { app } = await mountPad(three());

  pickOption(2);
  await waitFor(() => expect(checked()).toEqual(["false", "false", "true"]));
  expect(sends(app)).toHaveLength(1);
  expect(options()[2]?.classList.contains("is-picked")).toBe(true);
});

it("pk12_enter_and_space_on_a_focused_option_pick_it", async () => {
  const user = userEvent.setup();
  const { app } = await mountPad(three());

  at(0).focus();
  await user.keyboard("{Enter}");
  await waitFor(() => expect(checked()[0]).toBe("true"));
  at(1).focus();
  await user.keyboard(" ");
  await waitFor(() => expect(checked()).toEqual(["false", "true", "false"]));
  expect(sends(app)).toEqual([expect.objectContaining({ body: "picked A “Flow” in pick 1 of “Plan”" }), expect.objectContaining({ body: "changed pick to B “Grid” in pick 1 of “Plan”" })]);
});

it("pk12_a_second_click_on_the_picked_option_sends_nothing", async () => {
  const { app } = await mountPad(three());

  pickOption(1);
  pickOption(1);
  await waitFor(() => expect(checked()[1]).toBe("true"));
  pickOption(1);
  expect(sends(app)).toHaveLength(1);
});

it("pk12_the_options_are_a_radio_group_with_one_checked", async () => {
  await mountPad(three());

  expect(at(0).parentElement?.getAttribute("role")).toBe("radiogroup");
  expect(options().every((each) => each.getAttribute("role") === "radio" && !each.hasAttribute("aria-pressed"))).toBe(true);
  at(0).focus();
  fireEvent.keyDown(at(0), { key: "ArrowRight" });
  expect(document.activeElement).toBe(options()[1]);
  expect(checked()).toEqual(["false", "false", "false"]);
  pickOption(1);
  await waitFor(() => expect(checked()).toEqual(["false", "true", "false"]));
});

it("pk12_a_pick_leaves_the_line_and_the_options_where_they_were", async () => {
  await mountPad(three());
  const row = at(0).parentElement ?? document.body;
  const children = [...row.children];
  const delivery = document.querySelector(".block-delivery");

  pickOption(2);
  await waitFor(() => expect(line()).not.toBe(""));

  expect([...row.children]).toEqual(children);
  expect(document.querySelector(".block-delivery")).toBe(delivery);
  expect(options()).toHaveLength(3);
});

it("pk12_a_failed_send_marks_no_option_and_retry_sends_once", async () => {
  const { app } = await mountPad(three());
  let failing = true;

  app.handlers["message.send"] = (params) => {
    if (failing) throw new Error("daemon is down");

    return message(1, { to: params.to, body: params.body });
  };

  pickOption(0);
  await waitFor(() => expect(document.querySelector(".block-delivery button")).not.toBeNull());
  expect(checked()).toEqual(["false", "false", "false"]);
  expect(line()).toContain(copy.notSent("daemon is down"));
  failing = false;
  fireEvent.click(document.querySelector<HTMLButtonElement>(".block-delivery button") ?? document.body);
  await waitFor(() => expect(checked()[0]).toBe("true"));
  expect(sends(app)).toHaveLength(2);
});

it("pk12_a_todo_pick_and_a_walk_step_pick_send_on_one_click", async () => {
  const { app } = await mountPad(three(), undefined, "Fix the save toast");

  pickOption(1);
  await waitFor(() => expect(sends(app)).toEqual([expect.objectContaining({ body: "picked B “Grid” in pick 1 of “Fix the save toast”" })]));
});

it("pk13_the_line_stays_after_the_send_and_names_the_pick_and_the_door", async () => {
  await mountPad(three());

  pickOption(2);
  await waitFor(() => expect(line()).toBe(copy.pickSent(copy.pickLead("C", false), "docs")));
});

it("pk13_changing_the_pick_sends_changed_pick_to_and_updates_the_line", async () => {
  const { app } = await mountPad(three());

  pickOption(2);
  await waitFor(() => expect(checked()[2]).toBe("true"));
  pickOption(0);
  await waitFor(() => expect(line()).toBe(copy.pickSent(copy.pickLead("A", true), "docs")));
  expect(sends(app)[1]).toEqual(expect.objectContaining({ body: "changed pick to A “Flow” in pick 1 of “Plan”" }));
});

it("pk13_a_failed_change_keeps_the_earlier_pick_marked", async () => {
  const { app } = await mountPad(three());

  pickOption(2);
  await waitFor(() => expect(checked()[2]).toBe("true"));
  app.handlers["message.send"] = () => { throw new Error("daemon is down"); };

  pickOption(0);
  await waitFor(() => expect(line()).toContain(copy.notSent("daemon is down")));
  expect(checked()).toEqual(["false", "false", "true"]);
});

it("pk17_three_options_holding_tables_draw_each_caption_across_its_cell", async () => {
  const rows = "| | |\n|---|---|\n| a | one |\n| b | two |\n| c | three |\n| d | four |";
  const captions = ["One by one: Tom, then Aisha, then Ben", "You pick: ask or persuade one person", "All at once: one line, three replies"];

  await mountPad(block("docs", ...captions.map((caption) => option(caption, rows))));
  expect(options().map((each) => each.querySelector(".pick-caption")?.textContent)).toEqual(captions);

  for (const each of options()) {
    const caption = each.querySelector(".pick-caption");

    expect(caption?.childNodes).toHaveLength(1);
    expect(each.querySelectorAll(".pick-table tr")).toHaveLength(5);
    expect(each.querySelector(".pick-head")?.contains(each.querySelector(".pick-letter"))).toBe(true);
    expect(each.querySelector(".pick-head")?.contains(caption ?? null)).toBe(true);
  }
});

it("pk18_a_heading_with_inline_code_names_the_same_block_in_rupd_and_the_app", async () => {
  const { app } = await mountPad(`## \`/break-ui\` report (\`origin/main\` code audit)\n\n${three()}`);

  pickOption(0);
  await waitFor(() => expect(sends(app)).toHaveLength(1));
  expect(sends(app)[0]).toEqual(expect.objectContaining({ body: "picked A “Flow” in pick 1 under “/break-ui report (origin/main code audit)” of “Plan”" }));
});

it("pk18_a_block_with_no_place_sends_nothing_and_shows_one_error", async () => {
  const send = vi.fn();
  const host = document.createElement("div");

  document.body.appendChild(host);
  mountPick(() => new Map(), send)(host, { text: `agent: docs\n${option("One", code)}${option("Two", code)}`, readonly: true, replace: () => {} });
  pickOption(0);
  await waitFor(() => expect(host.textContent).toContain(copy.pickBlockMissing));
  expect(send).not.toHaveBeenCalled();
  host.remove();
});

it("pk18_walk_view_names_pick_blocks_with_heading_above_and_pad_wide_index_and_restores_recorded", async () => {
  const mounted = await mountAskBar([], null, undefined);

  mounted.app.handlers["pad.pick"] = () => picked("Clarify Flow Prototype", { id: "docs", name: "docs" });

  const text = [
    "## Taste Choice — Flow Layout",
    "",
    three(),
    "## Next Step",
    "",
    three(),
  ].join("\n");

  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}>
    <Walk
      name="Clarify Flow Prototype"
      home={null}
      text={text}
      picks={[{ block: "pick 1 under “Taste Choice — Flow Layout”", letter: "B" }]}
      storage={walkStorage("/project")}
      reducedMotion={() => true}
      onFinish={() => {}}
    />
  </ConnectedProjectContext></ToastHost>);

  await waitFor(() => expect(document.querySelector(".visual-pick")).not.toBeNull());
  expect(at(1).getAttribute("aria-pressed") ?? at(1).getAttribute("aria-checked")).toBe("true");
  expect(line()).toBe(copy.pickEarlier(copy.pickLead("B", false)));

  pickOption(0);
  await waitFor(() => expect(picks(mounted.app)).toHaveLength(1));
  expect(picks(mounted.app)[0]).toEqual({
    name: "Clarify Flow Prototype",
    block: "pick 1 under “Taste Choice — Flow Layout”",
    letter: "A",
    body: "changed pick to A “Flow” in pick 1 under “Taste Choice — Flow Layout” of “Clarify Flow Prototype”",
  });

  fireEvent.click(document.querySelector<HTMLButtonElement>(".walk-arrow[data-side='right']") ?? document.body);
  await waitFor(() => expect(document.querySelector<HTMLElement>("[data-walk]")?.dataset.step).toBe("2"));
  await waitFor(() => expect(line()).toBe(""));

  pickOption(2);
  await waitFor(() => expect(picks(mounted.app)).toHaveLength(2));
  expect(picks(mounted.app)[1]).toEqual({
    name: "Clarify Flow Prototype",
    block: "pick 2 under “Next Step”",
    letter: "C",
    body: "picked C “Plain” in pick 2 under “Next Step” of “Clarify Flow Prototype”",
  });
});
