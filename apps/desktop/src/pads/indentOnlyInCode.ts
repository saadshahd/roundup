import type { CrepeBuilder } from "@milkdown/crepe/builder";
import { indentConfig, indentPlugin } from "@milkdown/kit/plugin/indent";
import { codeBlockSchema } from "@milkdown/kit/preset/commonmark";
import { $shortcut } from "@milkdown/kit/utils";

const codeIndent = $shortcut((ctx) => ({
  Tab: (state, dispatch) => {
    const { $from, to } = state.selection;

    if ($from.parent.type !== codeBlockSchema.type(ctx)) return false;

    const { type, size } = ctx.get(indentConfig.key);

    dispatch?.(state.tr.insertText(type === "tab" ? "\t" : " ".repeat(size), to));

    return true;
  },
}));

export const indentOnlyInCode = (crepe: CrepeBuilder): CrepeBuilder => {
  void crepe.editor.remove(indentPlugin);
  crepe.editor.use(codeIndent);

  return crepe;
};
