// fallow-ignore-file duplicate-export -- glyphOf maps Kind to ink; railFixture finds rendered glyph elements by name.
import type { Kind } from "@contracts/Kind";

type Tone = "amber" | "red" | "grey" | "accent";

type Drawing = "ring" | "barred" | "quarter" | "disc" | "cross" | "check";

type Glyph = { drawing: Drawing; tone: Tone };

const GLYPHS: Record<Kind, Glyph> = {
  "needs-you": { drawing: "disc", tone: "amber" },
  error: { drawing: "cross", tone: "red" },
  blocked: { drawing: "barred", tone: "grey" },
  working: { drawing: "quarter", tone: "accent" },
  idle: { drawing: "ring", tone: "grey" },
  done: { drawing: "check", tone: "grey" },
};

const URGENCY_RANK: Record<Kind, number> = {
  error: 0,
  "needs-you": 1,
  blocked: 2,
  working: 3,
  idle: 4,
  done: 5,
};

export const glyphOf = (kind: Kind): Glyph => GLYPHS[kind];

export const hasInk = (glyph: Glyph): boolean => glyph.tone === "amber" || glyph.tone === "red";

export const byUrgency = (kinds: readonly Kind[]): Kind[] => kinds.toSorted((a, b) => URGENCY_RANK[a] - URGENCY_RANK[b]);
