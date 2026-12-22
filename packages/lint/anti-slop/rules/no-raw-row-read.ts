import { defineRule } from "@oxlint/plugins";

/** U365i: xterm's `getLine` returns row 0 again past the end of a full buffer, so a walk that waits for a missing row never ends. */
export const noRawRowReadRule = defineRule({
  meta: {
    type: "problem",
    docs: { description: "Reject .getLine( in the App outside terminal/rows.ts and tests." },
    messages: { raw: "Read a Terminal row with rowAt, and walk a wrapped line with wrapStart and wrapEnd (terminal/rows.ts): getLine never runs out of rows once the buffer is full." },
  },
  createOnce(context) {
    return {
      CallExpression(node) {
        const file = context.filename.replaceAll("\\", "/");

        if (!file.includes("/apps/desktop/src/") || /\.test\.tsx?$/.test(file) || file.endsWith("/apps/desktop/src/terminal/rows.ts")) return;
        const callee = node.callee;

        if (callee.type !== "MemberExpression" || callee.property.type !== "Identifier" || callee.property.name !== "getLine") return;
        context.report({ node, messageId: "raw" });
      },
    };
  },
});
