import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { Editor, editorViewCtx, parserCtx, commandsCtx } from "@milkdown/kit/core";
import type { EditorView } from "@milkdown/kit/prose/view";
import { addColAfterCommand } from "@milkdown/kit/preset/gfm";
import { TextSelection } from "@milkdown/kit/prose/state";
import { dashesOfShares, delimiterShares } from "./tableWidths";
import PadRichEditor from "./PadRichEditor";
import { ToastHost } from "../testing/toastHost";
import type { PadEditorHandle } from "./PadRichEditor";

Range.prototype.getClientRects ??= () => document.body.getClientRects();

Range.prototype.getBoundingClientRect ??= () => new DOMRect();

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const open = async (source: string) => {
  let handle: PadEditorHandle | undefined;
  let view: EditorView | undefined;
  let instance: Editor | undefined;
  const make = Editor.make.bind(Editor);
  vi.spyOn(Editor, "make").mockImplementation(() => {
    const editor = make();
    instance = editor;
    editor.onStatusChange((status) => {
      if (status === "Created") view = editor.action((ctx) => ctx.get(editorViewCtx));
    });

    return editor;
  });
  render(() => <ToastHost><PadRichEditor text={source} readonly={false} onChange={() => {}} onText={() => {}} onBlur={() => {}} onReady={(ready) => { handle = ready; }} /></ToastHost>);
  await waitFor(() => expect(handle).toBeDefined());

  if (!view || !handle || !instance) throw new Error("editor not ready");
  const editor = instance;
  const surface = view;

  const replace = (text: string) => {
    const doc = editor.action((ctx) => ctx.get(parserCtx)(text));

    if (!doc) throw new Error("fixture did not parse");
    surface.dispatch(surface.state.tr.replaceWith(0, surface.state.doc.content.size, doc.content));
  };

  return { handle, view: surface, replace, editor };
};


const resized = "| A    | B    | C   |\n|---|----------|-----|\n| one  | two  | six |";

const plain = "| A    | B    | C   |\n| ---- | ---- | --- |\n| one  | two  | six |";

const around = (table: string) => `before\n\n${table}\n\nafter\n`;

const widthsOf = (view: EditorView) => {
  const widths: number[] = [];
  view.state.doc.descendants((node) => {
    if (node.type.name === "table_header") widths.push(node.attrs.colwidth?.[0] ?? 0);
  });

  return widths;
};

const setColumnWidth = (view: EditorView, column: number, width: number) => {
  const tr = view.state.tr;
  view.state.doc.descendants((node, pos) => {
    if (node.type.name === "table") {
      node.forEach((row, rowOffset) => row.forEach((cell, cellOffset, index) => {
        if (index === column) tr.setNodeMarkup(pos + 2 + rowOffset + cellOffset, null, { ...cell.attrs, colwidth: [width] });
      }));
    }
  });
  view.dispatch(tr);
};

it("p9640b_dash_counts_map_to_shares_and_back", () => {
  expect(delimiterShares("| A | B | C |\n|---|----------|-----|")?.map((share) => Math.round(share * 100))).toEqual([17, 56, 28]);
  expect(delimiterShares("| A | B |\n| --- | --- |")).toBeNull();
  expect(dashesOfShares([0.01, 0.5, 0.49])).toEqual([3, 50, 49]);
});

it("p9640c_reopen_draws_saved_widths", async () => {
  const { view } = await open(around(resized));
  const widths = widthsOf(view);
  expect(widths.map((width) => Math.round(width / widths.reduce((sum, w) => sum + w, 0) * 18))).toEqual([3, 10, 5]);
  const columns = [...document.querySelectorAll<HTMLElement>("colgroup col")].map((col) => col.style.width);
  expect(columns).toEqual(widths.map((width) => `${width}px`));
});

it("p9640d_plain_table_draws_evenly", async () => {
  const { view, handle } = await open(around(plain));
  expect(widthsOf(view)).toEqual([0, 0, 0]);
  expect(document.querySelectorAll("colgroup col")).toHaveLength(0);
  expect(handle.getText()).toBe(around(plain));
});

it("p9640d_untouched_table_keeps_its_bytes", async () => {
  const { view, handle, replace } = await open(around(resized));
  expect(handle.getText()).toBe(around(resized));
  replace(`changed\n\n${resized}\n\nafter`);
  expect(handle.getText()).toBe(`changed\n\n${resized}\n\nafter\n`);
  expect(widthsOf(view).every(Boolean)).toBe(true);
});

it("p9640b_resize_rewrites_only_the_delimiter_row", async () => {
  const { view, handle } = await open(around(plain));
  setColumnWidth(view, 0, 300);
  setColumnWidth(view, 1, 100);
  const widths = widthsOf(view);
  expect(widths.every((width) => width && width >= 72)).toBe(true);
  const text = handle.getText() ?? "";
  const lines = text.split("\n");
  const expected = around(plain).split("\n");
  expect(lines.filter((line, i) => line !== expected[i])).toHaveLength(1);
  expect(lines[3]).toMatch(/^\| -{3,} \| -{3,} \| -{3,} \|$/);
  expect(lines[3]).not.toBe(expected[3]);
  const [first = 0, second = 0] = delimiterShares(lines.slice(2, 5).join("\n")) ?? [];
  expect(first).toBeGreaterThan(second);
  expect(text).not.toMatch(/<|:--/);
});

it("p9640a_resize_survives_table_controls", async () => {
  const { view, editor, handle } = await open(around(resized));
  const before = widthsOf(view);
  let cell = 0;

  view.state.doc.descendants((node, pos) => {
    if (!cell && node.type.name === "table_header") cell = pos;
  });

  view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, cell + 2)));
  editor.action((ctx) => ctx.get(commandsCtx).call(addColAfterCommand.key));
  const after = widthsOf(view);
  expect(after).toHaveLength(4);
  expect(after[0]).toBe(before[0]);
  expect(after.slice(2).every(Boolean)).toBe(true);
  const saved = delimiterShares((handle.getText() ?? "").split("\n").slice(2, 5).join("\n")) ?? [];
  expect(saved).toHaveLength(4);
  expect(saved[2] ?? 0).toBeGreaterThan(saved[0] ?? 1);
});
