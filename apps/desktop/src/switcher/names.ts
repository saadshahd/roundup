export type Name = { value: string; label: string; flat: string; order: number; at: number; number?: string };

const fold = (text: string): string => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

export const flatten = (text: string): string => ` ${fold(text).replace(/[^\p{L}\p{N}]+/gu, " ").trim()} `;

export const wordsOf = (query: string): string[] => flatten(query).split(" ").filter(Boolean);

const UNSPACED = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}]/u;

export const asksForWords = (query: string): boolean => wordsOf(query).join("").length > 1 || UNSPACED.test(query);

export const startsWord = (flat: string, word: string): boolean => flat.includes(UNSPACED.test(word) ? word : ` ${word}`);

const numberIn = (query: string): string | undefined => /^#?(\d+)$/.exec(query.trim())?.[1];

type Rank = readonly number[];

const byRank = (a: Rank, b: Rank): number => {
  for (const [at, part] of a.entries()) {
    const apart = part - (b[at] ?? 0);

    if (apart !== 0) return apart;
  }

  return 0;
};

const ranked = <T extends Name>(names: readonly T[], rankOf: (name: T) => Rank | null): T[] => names
  .flatMap(name => {
    const rank = rankOf(name);

    return rank ? [{ name, rank }] : [];
  })
  .sort((a, b) => byRank(a.rank, b.rank))
  .map(({ name }) => name);

export const isNumber = (name: Name, query: string): boolean => name.number !== undefined && name.number === numberIn(query);

export const namesHolding = <T extends Name>(names: readonly T[], query: string): T[] => {
  const words = wordsOf(query);
  const whole = ` ${words.join(" ")} `;
  const start = whole.trimEnd();

  if (words.length === 0) return [];

  return ranked(names, name => {
    if (isNumber(name, query)) return [0, 0, 0, 0, -name.at];

    let inside = 0;

    for (const word of words) {
      if (startsWord(name.flat, word)) continue;

      if (word.length < 2 || !name.flat.includes(word)) return null;
      inside += 1;
    }

    return [name.flat === whole ? 0 : 1, inside, name.order, name.flat.startsWith(start) ? 0 : 1, -name.at];
  });
};

const slipsAllowed = (word: string): number => word.length >= 8 ? 2 : word.length >= 4 ? 1 : 0;

const slipsToStart = (typed: string, word: string): number => {
  let before: number[] = [];
  let above = Array.from({ length: word.length + 1 }, (_, at) => at);
  const at = (row: readonly number[], index: number): number => row[index] ?? Infinity;

  for (let i = 1; i <= typed.length; i++) {
    const row = [i];

    for (let j = 1; j <= word.length; j++) {
      const swapped = i > 1 && j > 1 && typed[i - 1] === word[j - 2] && typed[i - 2] === word[j - 1];

      row[j] = Math.min(at(above, j) + 1, at(row, j - 1) + 1, at(above, j - 1) + (typed[i - 1] === word[j - 1] ? 0 : 1), swapped ? at(before, j - 2) + 1 : Infinity);
    }

    before = above;
    above = row;
  }

  return Math.min(...above);
};

export const namesNear = <T extends Name>(names: readonly T[], query: string): T[] => {
  const words = wordsOf(query);

  if (!words.some(word => slipsAllowed(word) > 0)) return [];

  return ranked(names, name => {
    let slips = 0;

    for (const word of words) {
      if (startsWord(name.flat, word)) continue;

      const allowed = slipsAllowed(word);

      const nearest = allowed === 0 ? Infinity : Math.min(Infinity, ...name.flat.split(" ")
        .filter(other => other[0] === word[0] && other.length >= word.length - allowed)
        .map(other => slipsToStart(word, other)));

      if (nearest > allowed) return null;
      slips += nearest;
    }

    return [slips, name.order, -name.at];
  });
};
