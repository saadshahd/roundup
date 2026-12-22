import { lexer, type Token, type Tokens } from "marked";
import { copy } from "./copy";

export type WalkStep = { title: string; text: string; marks: Tokens.Generic[] };

const words = (tokens: readonly Tokens.Generic[]): string => tokens.map(token => token.tokens ? words(token.tokens) : token.text ?? token.raw).join("");

const named = (title: string): Tokens.Generic[] => [{ type: "text", raw: title, text: title }];

export const walkSteps = (text: string, name: string): WalkStep[] => {
  const tokens = lexer(text);
  const uses = new Map<number, number>();

  for (const token of tokens) if (token.type === "heading") uses.set(token.depth, (uses.get(token.depth) ?? 0) + 1);

  const level = [...uses].flatMap(([depth, count]) => count >= 2 ? [depth] : []).sort((a, b) => a - b)[0];

  if (level === undefined) return [{ title: name, text, marks: named(name) }];

  const first = tokens.findIndex(token => token.type !== "space");
  const head = tokens[first];
  const titled = head?.type === "heading" && head.depth < level;
  const steps: { marks: Tokens.Generic[]; raw: string }[] = [];
  let before = "";

  tokens.forEach((token: Token, at) => {
    const last = steps.at(-1);

    if (titled && at === first) return;

    // SAFETY: a heading's inline tokens are generic tokens, with the text and children the outline reads.
    const inline = (token.type === "heading" ? token.tokens : []) as Tokens.Generic[];

    if (token.type === "heading" && token.depth === level) steps.push({ marks: words(inline).trim() ? inline : named(name), raw: "" });
    else if (last) last.raw += token.raw;
    else before += token.raw;
  });

  const overview = before.trim() === "" ? [] : [{ title: copy.walkOverview, text: before.trim(), marks: named(copy.walkOverview) }];

  return [...overview, ...steps.map(step => ({ title: words(step.marks).trim(), text: step.raw.trim(), marks: step.marks }))];
};

const plain = (text: string) => text.replace(/^#+/, "").split(/\s+/).filter(Boolean).join(" ").toLowerCase();

export const stepOfHeading = (steps: readonly WalkStep[], heading: string): number => {
  const wanted = plain(heading);

  return steps.findIndex(step => plain(step.title) === wanted || lexer(step.text).some(token => token.type === "heading" && plain(token.text) === wanted));
};
