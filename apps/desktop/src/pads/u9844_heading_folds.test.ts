import { Schema } from "@milkdown/kit/prose/model";
import { EditorState } from "@milkdown/kit/prose/state";
import { expect, it } from "vitest";
import { headingFolds } from "./headingFolds";

const schema = new Schema({
  nodes: {
    doc: { content: "block+" },
    paragraph: { content: "text*", group: "block" },
    heading: { content: "text*", group: "block", attrs: { level: { default: 1 } } },
    text: { group: "inline" },
  },
});

const foldsOf = (plugin: ReturnType<typeof headingFolds>, state: EditorState): Set<number> => {
  const folds: unknown = plugin.getState(state);

  if (!(folds instanceof Set)) throw new Error("fold state is not a Set");

  return folds;
};

it("u9844_a_transaction_that_changes_no_heading_keeps_its_folds", () => {
  const plugin = headingFolds();
  const key = plugin.spec.key;

  if (!key) throw new Error("heading folds plugin has no key");

  const doc = schema.node("doc", null, [schema.node("heading", { level: 1 }, schema.text("a")), schema.node("paragraph", null, schema.text("b"))]);
  const base = EditorState.create({ doc, plugins: [plugin] });
  const folded = base.apply(base.tr.setMeta(key, { pos: 0, folded: true }));
  const folds = foldsOf(plugin, folded);

  expect([...folds]).toEqual([0]);

  const typed = folded.apply(folded.tr.insertText("x", folded.doc.content.size - 1));

  expect(foldsOf(plugin, typed)).toBe(folds);

  const before = folded.apply(folded.tr.insertText("y", 2));

  expect([...foldsOf(plugin, before)]).toEqual([0]);

  const shifted = folded.apply(folded.tr.insert(0, schema.node("paragraph", null, schema.text("z"))));

  expect([...foldsOf(plugin, shifted)]).toEqual([3]);
});
