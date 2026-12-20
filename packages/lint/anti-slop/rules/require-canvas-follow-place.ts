import { defineRule } from "@oxlint/plugins";

const isHandleCallback = (node) => (node.key?.name ?? node.key?.value) === "excalidrawAPI" && (node.value?.type === "ArrowFunctionExpression" || node.value?.type === "FunctionExpression");

const isFollowPlace = (node) => node.callee.type === "Identifier" && node.callee.name === "followPlace";

export const requireCanvasFollowPlaceRule = defineRule({
  meta: {
    type: "problem",
    docs: { description: "Require followPlace beside every Excalidraw handle callback." },
    messages: { unfollowed: "Excalidraw caches its container's screen offset: call followPlace(host, () => api.refresh()) in this file." },
  },
  createOnce(context) {
    const callbacks = [];
    let followed = false;

    return {
      before() {
        callbacks.length = 0;
        followed = false;
      },
      Property(node) {
        if (isHandleCallback(node)) callbacks.push(node);
      },
      CallExpression(node) {
        if (isFollowPlace(node)) followed = true;
      },
      "Program:exit"() {
        if (!followed) for (const node of callbacks) context.report({ node, messageId: "unfollowed" });
      },
    };
  },
});
