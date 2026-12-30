import { lexer, type Token, type Tokens } from "marked";
import { copy } from "./copy";
import type { BlockPlace } from "./visualBlocks";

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

const fenceOf = (line: string): { mark: string; run: number; info: string } | null => {
  const first = line[0];

  if (first !== "`" && first !== "~") return null;
  let run = 0;

  while (line[run] === first) run++;

  if (run < 3) return null;

  return { mark: first, run, info: line.slice(run).trim() };
};

const headingOf = (line: string): string | null => {
  let hashes = 0;

  while (line[hashes] === "#") hashes++;

  if (hashes < 1 || hashes > 6 || line[hashes] !== " ") return null;
  const inline = line.slice(hashes + 1).trim().replace(/#+$/, "").trim();
  const [token] = lexer(`# ${inline}`);
  // SAFETY: a heading token's inline tokens are generic tokens.
  const tokens = token?.type === "heading" ? (token.tokens as Tokens.Generic[] | undefined) : undefined;

  return tokens ? words(tokens) : inline;
};

/** Compute each pick block's Pad-wide 1-based index and nearest heading above, matching `crates/pads/src/pick.rs`. */
export const pickPlaces = (text: string): BlockPlace[] => {
  const found: BlockPlace[] = [];
  let heading: string | null = null;
  let open: { mark: string; run: number; isPick: boolean } | null = null;

  for (const line of text.split(/\r?\n/)) {
    if (open) {
      const closing = fenceOf(line);

      if (closing && closing.mark === open.mark && closing.run >= open.run && closing.info === "") {
        if (open.isPick) found.push({ n: found.length + 1, heading });
        open = null;
      }

      continue;
    }

    const opened = fenceOf(line);

    if (opened) {
      open = { mark: opened.mark, run: opened.run, isPick: opened.info.toLowerCase() === "pick" };
      continue;
    }

    const nextHeading = headingOf(line);

    if (nextHeading !== null) heading = nextHeading;
  }

  return found;
};

/** Compute the starting 0-based Pad-wide pick index for each Walk step. */
export const stepPickOffsets = (steps: readonly WalkStep[]): number[] => {
  const offsets: number[] = [];
  let total = 0;

  for (const step of steps) {
    offsets.push(total);
    total += pickPlaces(step.text).length;
  }

  return offsets;
};
