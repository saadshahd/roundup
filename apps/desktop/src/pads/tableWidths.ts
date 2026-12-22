import type { Ctx } from "@milkdown/kit/ctx";
import { columnResizingPlugin, tableCellSchema, tableHeaderSchema } from "@milkdown/kit/preset/gfm";
import type { Node as DocumentNode, NodeType } from "@milkdown/kit/prose/model";
import { Plugin } from "@milkdown/kit/prose/state";
import { TableMap, columnResizing, columnResizingPluginKey, updateColumnsOnResize } from "@milkdown/kit/prose/tables";
import type { EditorView } from "@milkdown/kit/prose/view";
import type { MarkdownNode, NodeSchema, ParserState } from "@milkdown/kit/transformer";
import { $prose, $remark } from "@milkdown/kit/utils";
import type { CrepeBuilder } from "@milkdown/crepe/builder";

const basis = 720;

const minimum = 72;

const dashTotal = 100;

const tolerance = 0.005;

const delimiterCell = /^(\s*)(:?)-+(:?)(\s*)$/;

const pipes = (line: string) => [...line.matchAll(/(?<!\\)\|/g)].map((match) => match.index);

export const delimiterShares = (table: string): number[] | null => {
  const lines = table.split("\n").map((line) => line.replace(/\r$/, ""));
  const row = lines[1] ?? "";
  const dashes = row.split("|").filter((cell) => delimiterCell.test(cell)).map((cell) => cell.replace(/[^-]/g, "").length);

  if (dashes.length < 2 || dashes.every((count) => count === dashes[0])) return null;
  const padded = pipes(row).join();

  if (lines.every((line) => pipes(line).join() === padded)) return null;
  const total = dashes.reduce((sum, count) => sum + count, 0);

  return dashes.map((count) => count / total);
};

export const dashesOfShares = (shares: number[]): number[] => shares.map((share) => Math.max(3, Math.round(share * dashTotal)));

const sharesOf = (widths: number[]) => {
  const total = widths.reduce((sum, width) => sum + width, 0);

  return widths.map((width) => width / total);
};

export const columnWidths = (table: DocumentNode): number[] | null => {
  const widths: number[] = [];

  table.firstChild?.forEach((cell) => widths.push(cell.attrs.colwidth?.[0] ?? 0));

  return widths.length > 1 && widths.every((width) => width > 0) ? widths : null;
};

export const withWidths = (text: string, table: DocumentNode): string => {
  const widths = columnWidths(table);

  if (!widths) return text;
  const match = /^([^\n]*\n)([^\n]*)/.exec(text);
  const row = match?.[2];

  if (!match || row === undefined) return text;
  const wanted = sharesOf(widths);
  const current = delimiterShares(text) ?? wanted.map(() => 1 / wanted.length);

  if (current.length === wanted.length && wanted.every((share, i) => Math.abs(share - (current[i] ?? 0)) < tolerance)) return text;
  const dashes = dashesOfShares(wanted);
  let column = 0;

  const rewritten = row.split("|").map((cell) => {
    const parts = delimiterCell.exec(cell);

    if (!parts || column >= dashes.length) return cell;
    const [, lead = "", left = "", right = "", trail = ""] = parts;

    return `${lead}${left}${"-".repeat((dashes[column++] ?? 3) - left.length - right.length)}${right}${trail}`;
  }).join("|");

  return match[1] + rewritten + text.slice(match[0].length);
};

const tableWidthsRemark = $remark("pad-table-widths", () => () => (tree, file) => {
  const source = String(file);

  const visit = (node: MarkdownNode) => {
    if (node.type === "table" && node.position?.start.offset !== undefined && node.position.end.offset !== undefined) {
      const shares = delimiterShares(source.slice(node.position.start.offset, node.position.end.offset));

      if (shares) {
        node.children?.forEach((row) => row.children?.forEach((cell, i) => {
          const share = shares[i];

          if (share !== undefined) cell.colwidth = [Math.max(minimum, Math.round(share * basis))];
        }));
      }
    }

    node.children?.forEach(visit);
  };

  // SAFETY: the remark tree is the mdast root, whose children are the MarkdownNodes the parser consumes.
  visit(tree as MarkdownNode);
});

const cellRunner = (state: ParserState, node: MarkdownNode, type: NodeType) => {
  const paragraph = state.schema.nodes.paragraph;

  if (!paragraph) return;
  state.openNode(type, { alignment: node.align, colwidth: node.colwidth ?? null }).openNode(paragraph).next(node.children).closeNode().closeNode();
};

const withColwidth = (prev: (ctx: Ctx) => NodeSchema) => (ctx: Ctx): NodeSchema => {
  const base = prev(ctx);

  return { ...base, parseMarkdown: { ...base.parseMarkdown, runner: cellRunner } };
};

const widthCell = tableCellSchema.extendSchema(withColwidth);

const widthHeader = tableHeaderSchema.extendSchema(withColwidth);

const tables = (doc: DocumentNode) => {
  const found: { node: DocumentNode; pos: number }[] = [];

  doc.descendants((node, pos) => {
    if (node.type.name === "table") found.push({ node, pos });

    return node.type.name === "table" ? false : node.isBlock;
  });

  return found;
};

const before = (row: DocumentNode, column: number) => {
  let size = 0;

  for (let i = 0; i < column; i++) size += row.child(i).nodeSize;

  return size;
};

const tableOf = (view: EditorView, pos: number) => {
  const block = view.nodeDOM(pos);
  const table = block instanceof HTMLElement ? block.querySelector("tbody[data-content-dom]")?.parentElement : null;

  return table instanceof HTMLTableElement ? table : null;
};

const colgroupOf = (table: HTMLTableElement) => {
  const first = table.firstElementChild;

  return first instanceof HTMLTableColElement && first.nodeName === "COLGROUP" ? first : null;
};

/** The colgroup Crepe's table lacks, so the drag's own preview and the saved widths draw on the same columns; a table with no widths keeps it empty, so the preview never writes into the table body. */
const draw = (view: EditorView, missingOnly = false) => {
  for (const { node, pos } of tables(view.state.doc)) {
    const table = tableOf(view, pos);
    const existing = table && colgroupOf(table);

    if (!table || (missingOnly && existing)) continue;
    const colgroup = existing || table.prepend(document.createElement("colgroup")) || colgroupOf(table);

    if (!colgroup) continue;

    if (columnWidths(node)) {
      updateColumnsOnResize(node, colgroup, table, minimum);
    } else {
      colgroup.replaceChildren();
      table.style.width = "";
      table.style.minWidth = "";
    }
  }
};

interface Drag {
  pos: number;
  column: number;
  widths: number[];
  startX: number;
}

const moveOf = (drag: Drag, offset: number) => {
  const left = drag.widths[drag.column] ?? 0;
  const right = drag.widths[drag.column + 1] ?? 0;

  return Math.min(Math.max(offset, minimum - left), right - minimum);
};

const movedWidths = (drag: Drag, move: number) => drag.widths.map((width, i) => i === drag.column ? width + move : i === drag.column + 1 ? width - move : width);

const dragOf = (view: EditorView, startX: number): Drag | null => {
  const handle = columnResizingPluginKey.getState(view.state)?.activeHandle ?? -1;

  if (handle < 0) return null;
  const $cell = view.state.doc.resolve(handle);
  const table = $cell.node(-1);
  const column = TableMap.get(table).colCount($cell.pos - $cell.start(-1)) + ($cell.nodeAfter?.attrs.colspan ?? 1) - 1;
  const dom = tableOf(view, $cell.before(-1));
  const cells = dom?.rows[0]?.cells;

  if (!cells || column + 1 >= cells.length) return null;

  return { pos: $cell.before(-1), column, widths: [...cells].map((cell) => cell.offsetWidth), startX };
};

const preview = (view: EditorView, drag: Drag, move: number) => {
  const table = tableOf(view, drag.pos);
  const colgroup = table && colgroupOf(table);

  if (!table || !colgroup) return;
  const widths = movedWidths(drag, move);

  widths.forEach((width, i) => { const col = colgroup.children[i];

 if (col instanceof HTMLElement) col.style.width = `${width}px`; });
  table.style.width = `${widths.reduce((sum, width) => sum + width, 0)}px`;
  table.style.minWidth = "";
};

const columns = () => {
  let current: EditorView | undefined;
  let drag: Drag | null = null;

  return new Plugin({
    view: (view) => {
      current = view;
      draw(view);
      // The table block's Vue app replaces its `table` element after content changes, taking the colgroup with it.
      const observer = new MutationObserver(() => draw(view, true));

      observer.observe(view.dom, { childList: true, subtree: true });

      const press = (event: MouseEvent) => {
        if (event.button !== 0 || !columnResizingPluginKey.getState(view.state)?.dragging) return;
        drag = dragOf(view, event.clientX);

        if (!drag) return;
        view.dom.style.userSelect = "none";
        const move = (next: MouseEvent) => { if (drag) preview(view, drag, moveOf(drag, next.clientX - drag.startX)); };

        const release = () => {
          // listener-owner: the plugin view owns the drag listeners; release and destroy remove them.
          window.removeEventListener("mousemove", move);
          // listener-owner: the plugin view owns the drag listeners; release and destroy remove them.
          window.removeEventListener("mouseup", release);
          view.dom.style.userSelect = "";
          drag = null;
        };

        // listener-owner: the plugin view owns the drag listeners; release and destroy remove them.
        window.addEventListener("mousemove", move);
        // listener-owner: the plugin view owns the drag listeners; release and destroy remove them.
        window.addEventListener("mouseup", release);
      };

      // listener-owner: the plugin view owns the drag listeners; release and destroy remove them.
      document.addEventListener("mousedown", press);

      return {
        update: (next, previous) => { if (next.state.doc !== previous.doc) draw(next); },
        // listener-owner: the plugin view owns the drag listeners; release and destroy remove them.
        destroy: () => { observer.disconnect(); document.removeEventListener("mousedown", press); },
      };
    },
    appendTransaction: (transactions, _old, state) => {
      if (!transactions.some((transaction) => transaction.docChanged)) return null;
      const tr = state.tr;

      for (const { node, pos } of tables(state.doc)) {
        const header = node.firstChild;

        if (!header || header.childCount < 2) continue;
        const own: number[] = [];
        header.forEach((cell) => own.push(cell.attrs.colwidth?.[0] ?? 0));
        const known = own.filter((width) => width > 0);

        if (known.length === 0) continue;
        const fallback = known.reduce((sum, width) => sum + width, 0) / known.length;

        const dragged = drag?.pos === pos ? drag : null;
        const edge = dragged ? own[dragged.column] ?? 0 : 0;

        if (dragged && edge > 0) {
          drag = null;
          own.splice(0, own.length, ...movedWidths(dragged, moveOf(dragged, edge - (dragged.widths[dragged.column] ?? 0))));
        }

        const widths = own.map((width, column) => {
          const cell = width > 0 ? null : current?.nodeDOM(pos + 2 + before(header, column));

          return Math.max(minimum, width > 0 ? width : cell instanceof HTMLElement && cell.offsetWidth > 0 ? cell.offsetWidth : fallback);
        });

        node.forEach((row, rowOffset) => row.forEach((cell, cellOffset, column) => {
          if (cell.attrs.colwidth?.[0] === widths[column]) return;
          tr.setNodeMarkup(pos + 2 + rowOffset + cellOffset, null, { ...cell.attrs, colwidth: [widths[column]] });
        }));
      }

      return tr.docChanged ? tr : null;
    },
  });
};

const resizing = $prose(() => columnResizing({ cellMinWidth: minimum, defaultCellMinWidth: minimum, View: null }));

const columnsPlugin = $prose(columns);

/** P9640a: Crepe's table view has no colgroup, so the library's drag preview would write its columns into the table body; this swaps in the same `columnResizing` with a readable minimum and gives the table the colgroup first. */
export const tableWidths = (crepe: CrepeBuilder): CrepeBuilder => {
  for (const plugin of [columnResizingPlugin, tableCellSchema, tableHeaderSchema]) void crepe.editor.remove(plugin);
  // One instance each: an editor mounted twice (U6249d) must not add a second keyed `columnResizing`.
  crepe.editor.use(widthCell).use(widthHeader).use(tableWidthsRemark).use(resizing).use(columnsPlugin);

  return crepe;
};
