import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createElement } from "react";
import { copy } from "./copy";
import { AGENT, openPad, openShelf, openWalk, padOf, waitForReload } from "./padsFixture";
import PadRichEditor from "./PadRichEditor";
import { padReadTextStorage } from "./padRead";
import { ToastHost } from "../testing/toastHost";
import { setLinkOpener } from "./boxLines";
import { boxLinkOpener } from "../terminal/boxLink";
import type { CanvasApi } from "./drawingBlock";
import type { MermaidApi } from "./mermaidBlock";
import { bundledRenderers, useRenderers } from "./visualKinds";

const clicks = `  click plan href "https://example.com/plan" "Plan comes first"
  click ship href "https://example.com/ship"
  click bad href "javascript:alert(1)" "<img src=x onerror=window.hit=1>"`;

const flow = `flowchart TD
  plan[Plan] --> ship[Ship]
  ship --> bad[Bad]
  bad --> plain[Plain]
${clicks}`;

const rendered: string[] = [];

const node = (id: string, n: number) => `<g class="node" id="flowchart-${id}-${n}"><rect width="10" height="10"></rect><text>${id}</text></g>`;

const mermaid: MermaidApi = {
  initialize: () => undefined,
  parse: async () => undefined,
  render: async (_id, text) => {
    rendered.push(text);

    return { svg: `<svg>${node("plan", 0)}${node("ship", 1)}${node("bad", 2)}${node("plain", 3)}</svg>` };
  },
};

const boxes = [
  { id: "plan", version: 1, x: 0, y: 0, width: 100, height: 50 },
  { id: "ship", version: 1, x: 200, y: 0, width: 100, height: 50 },
  { id: "bad", version: 1, x: 400, y: 0, width: 100, height: 50 },
  { id: "plain", version: 1, x: 600, y: 0, width: 100, height: 50 },
];

const canvas: CanvasApi = {
  convertToExcalidrawElements: (skeleton) => skeleton.map((element) => ({ id: String(element.id), version: 1 })),
  restoreElements: (stored) => stored.map((element) => ({ id: String(element.id), version: element.version ?? 1 })),
  fromMermaid: async () => boxes,
  exportToSvg: async () => "",
  Excalidraw: () => createElement("div", { className: "excalidraw" }, "canvas"),
};

const opened: unknown[] = [];

const must = <T,>(value: T | null | undefined): T => {
  if (value === null || value === undefined) throw new Error("missing");

  return value;
};

const MARKUP_LINE = "<img src=x onerror=window.hit=1>";

const SCRIPT_LINK = "javascript:alert(1)";

const PLAN_LINE = "Plan comes first";

const SECOND_LINE = "Second drawing";

const PLAN_LINK = "https://example.com/plan";

const SHIP_LINK = "https://example.com/ship";

window.matchMedia ??= (query) => ({ matches: false, media: query, onchange: null, addListener: () => undefined, removeListener: () => undefined, addEventListener: () => undefined, removeEventListener: () => undefined, dispatchEvent: () => false });

beforeEach(() => {
  useRenderers({ ...bundledRenderers, mermaid: async () => mermaid, canvas: async () => canvas });
  setLinkOpener(boxLinkOpener(async (target) => {
    opened.push(target);
  }));
});

afterEach(() => {
  cleanup();
  useRenderers(bundledRenderers);
  rendered.length = 0;
  opened.length = 0;
});

type Kind = { name: string; fence: string; pick: (id: string) => Promise<void>; ground: () => Promise<void>; selected: () => string[] };

const mermaidKind: Kind = {
  name: "mermaid",
  fence: "mermaid",
  pick: async (id) => {
    const target = await waitFor(() => {
      const found = document.querySelector(`[id^="flowchart-${id}-"]`);

      if (!found) throw new Error("no box");

      return found;
    });

    fireEvent.click(must(target.querySelector("rect")));
  },
  ground: async () => {
    fireEvent.click(must(document.querySelector(".visual-mermaid svg")));
  },
  selected: () => [...document.querySelectorAll(".visual-mermaid .is-selected")].map((found) => must(found.id.split("-")[1])),
};

const canvasKind: Kind = {
  name: "excalidraw",
  fence: "excalidraw",
  pick: async (id) => {
    const at = must(boxes.find((box) => box.id === id));

    fireEvent.click(await waitFor(() => {
      const surface = document.querySelector(".visual-drawing-surface");

      if (!surface) throw new Error("no canvas");

      return surface;
    }), { clientX: at.x + 5, clientY: at.y + 5 });
  },
  ground: async () => {
    fireEvent.click(must(document.querySelector(".visual-drawing-surface")), { clientX: 900, clientY: 900 });
  },
  selected: () => [...document.querySelectorAll(".visual-drawing .box-selected")].map((found) => must(found instanceof HTMLElement ? found.dataset.box : null)),
};

const kinds = [mermaidKind, canvasKind];

const open = async (kind: Kind, text = flow) => {
  const result = await openShelf([padOf("note", AGENT, `\`\`\`${kind.fence}\n${text}\n\`\`\`\n`)]);

  await openPad("note");

  return result;
};

/** How many elements of a kind the root holds with exactly this text. */
const said = (root: HTMLElement | null, kind: "line" | "link", text: string) =>
  root ? within(root).queryAllByText(text, { selector: `.box-${kind}` }).length : 0;

const place = () => document.querySelector<HTMLElement>(".box-place:not([hidden])");

describe("db1 a box carries one line and one link in its block's source", () => {
  it.each(kinds)("db1_a_click_statement_gives_its_box_a_line_and_a_link ($name)", async (kind) => {
    await open(kind);
    await kind.pick("plan");
    expect(said(place(), "line", PLAN_LINE)).toBe(1);
    expect(said(place(), "link", PLAN_LINK)).toBe(1);

    await kind.pick("ship");
    expect(place()?.querySelector(".box-line")).toBeNull();
    expect(said(place(), "link", SHIP_LINK)).toBe(1);
  });

  it.each(kinds)("db1_clicking_a_box_writes_nothing ($name)", async (kind) => {
    const { app, connected, state } = await open(kind);
    const source = state.pads[0]?.text;
    const field = must(document.querySelector(".ProseMirror"));

    await kind.pick("plan");
    await kind.ground();
    fireEvent.focusOut(field);
    connected.padCentre.close();
    await new Promise((done) => setTimeout(done, 0));

    expect(app.calls.filter((call) => call.method === "pad.write")).toHaveLength(0);
    expect(state.pads[0]?.text).toBe(source);
  });

  it.each(kinds)("db1_a_line_is_text_and_an_unsafe_link_is_inert ($name)", async (kind) => {
    await open(kind);
    await kind.pick("bad");

    expect(said(place(), "line", MARKUP_LINE)).toBe(1);
    expect(place()?.querySelector("img")).toBeNull();
    expect(place()?.querySelector("button.box-link")).toBeNull();
    expect(said(place(), "link", SCRIPT_LINK)).toBe(1);
    fireEvent.click(must(must(place()).querySelector(".box-link")));
    expect(opened).toEqual([]);
    expect("hit" in window).toBe(false);
  });

  it("db1_a_drawn_diagram_has_no_click_statement_of_its_own", async () => {
    await open(mermaidKind);
    await mermaidKind.pick("plan");
    expect(rendered[0]).not.toContain("click");
    expect(rendered[0]).toContain("plan[Plan] --> ship[Ship]");
  });
});

describe("db2 a click on a box shows its line and link under the drawing", () => {
  it.each(kinds)("db2_a_click_shows_the_line_and_the_address_under_the_drawing ($name)", async (kind) => {
    await open(kind);
    expect(document.querySelector(".box-place:not([hidden])")).toBeNull();
    await kind.pick("plan");

    const shown = place();

    expect(said(shown, "link", PLAN_LINK)).toBe(1);
    expect(shown?.closest(".visual-block")).not.toBeNull();
  });

  it.each(kinds)("db2_the_clicked_box_shows_selected ($name)", async (kind) => {
    await open(kind);
    await kind.pick("plan");
    expect(kind.selected()).toEqual(["plan"]);
    await kind.pick("ship");
    expect(kind.selected()).toEqual(["ship"]);
  });

  it.each(kinds)("db2_a_click_on_the_link_opens_it_as_a_terminal_link_does ($name)", async (kind) => {
    await open(kind);
    await kind.pick("plan");
    expect(opened).toEqual([]);
    fireEvent.click(must(must(place()).querySelector("button.box-link")));
    await waitFor(() => expect(opened).toEqual([{ kind: "url", url: "https://example.com/plan" }]));
  });

  it.each(kinds)("db2_another_box_replaces_and_the_ground_clears ($name)", async (kind) => {
    await open(kind);
    await kind.pick("plan");
    await kind.pick("ship");
    expect(said(place(), "link", SHIP_LINK)).toBe(1);
    expect(kind.selected()).toEqual(["ship"]);

    await kind.ground();
    expect(place()).toBeNull();
    expect(kind.selected()).toEqual([]);
  });

  it("db2_two_drawings_keep_separate_places", async () => {
    const other = flow.replace("Plan comes first", "Second drawing");

    await openShelf([padOf("note", AGENT, `\`\`\`mermaid\n${flow}\n\`\`\`\n\n\`\`\`mermaid\n${other}\n\`\`\`\n`)]);
    await openPad("note");
    await waitFor(() => expect(document.querySelectorAll(".visual-mermaid svg")).toHaveLength(2));

    const [first, second] = [...document.querySelectorAll<HTMLElement>(".visual-mermaid")];

    fireEvent.click(must(must(first).querySelector("rect")));
    fireEvent.click(must(must(second).querySelector("rect")));
    expect(said(must(first), "line", PLAN_LINE)).toBe(1);
    expect(said(must(second), "line", SECOND_LINE)).toBe(1);

    fireEvent.click(must(must(second).querySelector("svg")));
    expect(must(first).querySelector(".box-place:not([hidden])")).not.toBeNull();
    expect(must(second).querySelector(".box-place:not([hidden])")).toBeNull();
  });
});

describe("db3 a box with no line and no link behaves as today", () => {
  it.each(kinds)("db3_a_plain_box_shows_nothing_and_clears_the_place ($name)", async (kind) => {
    await open(kind);
    await kind.pick("plan");
    await kind.pick("plain");

    expect(place()).toBeNull();
    expect(kind.selected()).toEqual([]);
  });

  it("db3_a_drawing_with_no_click_statement_has_no_place", async () => {
    await open(mermaidKind, "flowchart TD\n  plan --> ship");
    await waitFor(() => expect(document.querySelector(".visual-mermaid svg")).not.toBeNull());
    fireEvent.click(must(document.querySelector("rect")));
    expect(document.querySelector(".box-place")).toBeNull();
  });

  it("db3_a_scene_has_no_box_lines", async () => {
    await open(canvasKind, '{"type":"excalidraw","version":2,"elements":[]}');
    await waitFor(() => expect(document.querySelector(".visual-drawing-surface")).not.toBeNull());
    expect(document.querySelector(".box-place")).toBeNull();
  });

  it("db3_a_walk_step_and_a_todo_body_draw_the_same_boxes", async () => {
    await openShelf([padOf("note", AGENT, `\`\`\`mermaid\n${flow}\n\`\`\`\n`)]);
    await openWalk("note");
    await mermaidKind.pick("plan");
    expect(said(place(), "line", PLAN_LINE)).toBe(1);
    cleanup();

    render(() => <ToastHost><PadRichEditor item="todo" label="Body" text={`\`\`\`mermaid\n${flow}\n\`\`\`\n`} readonly={false} autofocus={false} onChange={() => {}} onText={() => {}} onBlur={() => {}} onReady={() => {}} /></ToastHost>);
    await mermaidKind.pick("ship");
    expect(said(place(), "link", SHIP_LINK)).toBe(1);
    expect(mermaidKind.selected()).toEqual(["ship"]);
  });

  it("db3_the_changes_view_is_unchanged", async () => {
    padReadTextStorage("/p").write({});
    const before = `\`\`\`mermaid\nflowchart TD\n  plan --> ship\n\`\`\`\n`;
    const opened = await openShelf([{ ...padOf("note", AGENT, before), revision: 3 }], false, false, "/p", { read: { "fixture-note": "3" } });

    await openPad("note");
    opened.state.pads = [{ ...padOf("note", AGENT, `${before}\n\`\`\`mermaid\n${flow}\n\`\`\`\n`), revision: 4 }];
    opened.app.emit({ actor: AGENT, name: "pad.changed", data: { name: "note" } });
    await waitForReload(opened.app, 1);
    fireEvent.click(await screen.findByRole("button", { name: copy.changesSince }));

    const changes = await waitFor(() => must(document.querySelector(".pad-changes")));

    expect(changes.querySelector(".visual-block, .box-place, svg")).toBeNull();
    expect([...changes.querySelectorAll('[data-change="added"]')].map((row) => row.textContent)).toContain(`  click plan href "${PLAN_LINK}" "${PLAN_LINE}"`);
  });
});
