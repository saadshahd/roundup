import type { Ctx } from "@milkdown/kit/ctx";
import { parserCtx, remarkCtx, schemaCtx, serializerCtx } from "@milkdown/kit/core";
import type { Node as DocumentNode } from "@milkdown/kit/prose/model";
import { ParserState } from "@milkdown/kit/transformer";
import type { MarkdownNode } from "@milkdown/kit/transformer";
import { diffArrays } from "diff";
import { withWidths } from "./tableWidths";

const comparable = (node: DocumentNode): DocumentNode => {
  if (node.isLeaf) return node;
  const content: DocumentNode[] = [];
  node.forEach((child) => content.push(comparable(child)));

  const cell = node.type.name === "table_cell" || node.type.name === "table_header";
  const attrs = node.type.name === "heading" ? { ...node.attrs, id: "" } : cell ? { ...node.attrs, colwidth: null } : node.attrs;

  return node.type.create(attrs, content, node.marks);
};

const resizeKept = (source: string, blocks: { from: number; to: number }[], nodes: DocumentNode[], cursor: number) => {
  let text = "";

  blocks.forEach((block, i) => {
    const kept = source.slice(block.from, block.to);
    const resized = withWidths(kept, nodes[i]!);

    if (resized === kept) return;
    text += source.slice(cursor, block.from) + resized;
    cursor = block.to;
  });

  return { text, cursor };
};

const afterStartsOf = (changes: { added?: boolean; removed?: boolean; count: number }[]) => {
  let at = 0;

  return changes.map((change) => {
    const start = at;

    if (!change.removed) at += change.count;

    return start;
  });
};

const equal = (left: DocumentNode, right: DocumentNode) => comparable(left).eq(comparable(right));

const children = (doc: DocumentNode, caretNodes: WeakSet<DocumentNode>) => {
  const nodes: DocumentNode[] = [];
  doc.forEach((node) => nodes.push(node));

  if (nodes.at(-1) && caretNodes.has(nodes.at(-1)!) && nodes.at(-1)!.content.size === 0) nodes.pop();

  return nodes;
};

const emptyParagraph = (node: DocumentNode) => node.type.name === "paragraph" && node.content.size === 0;

type Block = { node: DocumentNode; from: number; to: number };

const sameNodes = (left: DocumentNode[], right: DocumentNode[]) => left.length === right.length && left.every((node, i) => equal(node, right[i]!));

const sourceBlocks = (tree: MarkdownNode, schema: ParserState["schema"]): Block[] | null => {
  const blocks: Block[] = [];
  let previousEnd = 0;

  for (const child of tree.children ?? []) {
    const parser = new ParserState(schema);
    parser.next({ ...tree, children: [child] });
    const parsed = parser.toDoc();
    const from = child.position?.start.offset;
    const to = child.position?.end.offset;

    if (!parsed || parsed.childCount === 0) continue;

    if (parsed.childCount !== 1 || from === undefined || to === undefined || from < previousEnd) return null;

    blocks.push({ node: parsed.child(0), from, to });
    previousEnd = to;
  }

  return blocks;
};

const asWritten = (node: DocumentNode, reparsed: DocumentNode | null | undefined, test: (written: DocumentNode) => boolean) =>
  test(node) || (reparsed?.childCount === 1 && test(reparsed.child(0)));

const alignBlocks = (nodes: DocumentNode[], blocks: Block[], reparse: (node: DocumentNode) => DocumentNode | null | undefined, previousEnd: number, blankSource: boolean): Block[] | null => {
  let sourceIndex = 0;
  const aligned: Block[] = [];

  for (const node of nodes) {
    const block = blocks[sourceIndex];
    const normalized = !block || !equal(block.node, node) ? reparse(node) : null;

    if (block && asWritten(node, normalized, written => equal(block.node, written))) {
      aligned.push(block);
      sourceIndex++;
    } else if (asWritten(node, normalized, emptyParagraph) && (blocks.length > 0 || blankSource)) {
      const position = block?.from ?? previousEnd;
      aligned.push({ node, from: position, to: position });
    } else return null;
  }

  return sourceIndex === blocks.length ? aligned : null;
};

const readsBack = (markdown: string, nodes: DocumentNode[], parse: (markdown: string) => DocumentNode | null | undefined, serialize: (nodes: DocumentNode[]) => string, caretNodes: WeakSet<DocumentNode>) => {
  const written = (doc: DocumentNode) => children(doc, caretNodes).filter(node => !emptyParagraph(node));
  const reparsed = parse(markdown);

  if (!reparsed) return false;
  const reconciled = written(reparsed);

  if (sameNodes(reconciled, nodes.filter(node => !emptyParagraph(node)))) return true;
  const supported = parse(serialize(nodes));

  return !!supported && sameNodes(reconciled, written(supported));
};

export const sourceForDocument = (
  originalSource: string,
  originalDocument: DocumentNode,
  currentDocument: DocumentNode,
  ctx: Ctx,
  caretNodes: WeakSet<DocumentNode>,
): string | null => {
  if (currentDocument.eq(originalDocument)) return originalSource;

  const remark = ctx.get(remarkCtx);
  // SAFETY: Milkdown's configured remark processor returns the MarkdownNode tree consumed by ParserState.
  const tree = remark.runSync(remark.parse(originalSource), originalSource) as MarkdownNode;
  const schema = ctx.get(schemaCtx);
  const newline = originalSource.includes("\r\n") ? "\r\n" : "\n";

  // Milkdown drops a final empty paragraph as a caret target; append one so edited empties serialize too.
  const serialize = (nodes: DocumentNode[]) => ctx.get(serializerCtx)(schema.topNodeType.create(null, [...nodes, schema.nodes.paragraph!.create()]))
    .replace(/\n$/, "").replace(/\n/g, newline);

  const blocks = sourceBlocks(tree, schema);

  if (!blocks) return null;
  const previousEnd = blocks.at(-1)?.to ?? 0;
  const before = children(originalDocument, caretNodes);
  const after = children(currentDocument, caretNodes);

  if (!originalSource.trim() && blocks.length === 0 && before.length === 1) {
    const supported = ctx.get(parserCtx)(serialize(before));

    if (supported?.childCount === 1 && emptyParagraph(supported.child(0))) {
      blocks.push({ node: before[0]!, from: 0, to: originalSource.length });
    }
  }

  const aligned = alignBlocks(before, blocks, node => ctx.get(parserCtx)(serialize([node])), previousEnd, !originalSource.trim());

  if (!aligned) return null;
  blocks.splice(0, blocks.length, ...aligned);

  const retained = new Set(after.filter((node) => before.includes(node)));

  const changes = diffArrays(before, after, {
    comparator: (left, right) => left === right || (!retained.has(left) && equal(left, right)),
  });

  const removed = new Set<DocumentNode>();
  let index = 0;
  const afterStarts = afterStartsOf(changes);

  for (const change of changes) {
    if (change.removed) change.value.forEach((node) => removed.add(node));
  }

  const moved = new Set<DocumentNode>();
  let ambiguousMove = false;

  const addedText = (nodes: DocumentNode[]) => nodes.map((node) => {
    const exact = before.indexOf(node);

    const candidates = exact !== -1 && removed.has(node) && !moved.has(node)
      ? [blocks[exact]!]
      : blocks.filter((block, i) => removed.has(before[i]!) && !moved.has(before[i]!) && equal(block.node, node));

    if (candidates.length > 1 && new Set(candidates.map((block) => originalSource.slice(block.from, block.to))).size > 1) ambiguousMove = true;

    if (candidates.length === 1) {
      const block = candidates[0]!;
      moved.add(before[blocks.indexOf(block)]!);

      return withWidths(originalSource.slice(block.from, block.to), node);
    }

    return withWidths(serialize([node]), node);
  }).join(newline + newline);

  let result = "";
  let cursor = 0;

  for (let c = 0; c < changes.length; c++) {
    const change = changes[c]!;

    if (!change.added && !change.removed) {
      const resized = resizeKept(originalSource, blocks.slice(index, index + change.count), after.slice(afterStarts[c], afterStarts[c]! + change.count), cursor);
      result += resized.text;
      cursor = resized.cursor;

      index += change.count;
      continue;
    }

    const start = index;
    const deleted = change.removed ? change.count : 0;
    const addition = change.added ? change : changes[c + 1]?.added ? changes[++c] : undefined;
    index += deleted;
    const from = blocks[start]?.from ?? previousEnd;
    const end = deleted ? blocks[index - 1]!.to : from;
    result += originalSource.slice(cursor, from);
    const text = addition && (!deleted || addition.count !== deleted) ? addedText(addition.value) : "";

    if (deleted) {
      const gaps = blocks.slice(start, index - 1).map((block, offset) =>
        originalSource.slice(block.to, blocks[start + offset + 1]!.from),
      );

      const opaque = gaps.some((gap) => /\S/.test(gap));

      if (addition && from === end) {
        result += (start > 0 && from === previousEnd ? newline + newline : "")
          + addedText(addition.value) + (index < blocks.length ? newline + newline : "");
      } else if (addition?.count === deleted) {
        result += addition.value.map((node, offset) => addedText([node]) + (gaps[offset] ?? "")).join("");
      } else {
        if (opaque) return null;
        result += text;
      }

      cursor = end;

      if (!addition && !opaque) {
        if (index === blocks.length && start > 0) {
          const precedingGap = originalSource.slice(blocks[start - 1]!.to, from);

          if (!/\S/.test(precedingGap)) result = result.slice(0, result.length - precedingGap.length);
        }

        const next = blocks[index];
        const gapEnd = next?.from ?? originalSource.length;
        const gap = originalSource.slice(end, gapEnd);

        if (next && !/\S/.test(gap)) cursor = gapEnd;
      }
    } else {
      const prefix = start === blocks.length && from > 0 ? newline + newline : "";
      result += prefix + text + (start < blocks.length ? newline + newline : "");
      cursor = from;
    }
  }

  if (ambiguousMove) return null;

  result += originalSource.slice(cursor);

  return readsBack(result, after, markdown => ctx.get(parserCtx)(markdown), serialize, caretNodes) ? result : null;
};
