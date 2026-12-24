import { expect, it } from "vitest";
import { flatten, namesHolding, namesNear, type Name } from "./names";

const name = (label: string, order = 0, at = 0): Name => ({ value: label, label, flat: flatten(label), order, at });

const PAD = 1, TODO = 2, ACTION = 3, DONE = 4;

const matching = (query: string, ...names: Name[]) => namesHolding(names, query).map(({ label }) => label);

const near = (query: string, ...names: Name[]) => namesNear(names, query).map(({ label }) => label);

it.each([
  ["the whole name comes first, whatever its kind", "help", [name("Help the crew"), name("Help", ACTION)], ["Help", "Help the crew"]],
  ["a word's start beats the inside of a word", "old", [name("Folded chart"), name("Old pier", DONE)], ["Old pier", "Folded chart"]],
  ["kinds keep their order", "tide", [name("Tide log", DONE), name("Tide key", ACTION), name("Tide job", TODO), name("Tide pad", PAD), name("Tide agent")], ["Tide agent", "Tide pad", "Tide job", "Tide key", "Tide log"]],
  ["a name's start, then the latest", "tide", [name("Spring tide", 0, 9), name("Tide one", 0, 1), name("Tide two", 0, 2)], ["Tide two", "Tide one", "Spring tide"]],
  ["every word, in any order, without case or accents", "tides PRUFUNG", [name("Pr\u00fcfung der Tides"), name("Tides")], ["Pr\u00fcfung der Tides"]],
  ["a Todo's number comes first", "#12", [name("12 boats"), { ...name("Paint", TODO), number: "12" }], ["Paint", "12 boats"]],
  ["one letter matches word starts only", "o", [name("Folded"), name("Oar")], ["Oar"]],
  ["a word inside unspaced writing", "速く", [name("検索を速くする")], ["検索を速くする"]],
] as const)("u5240b_names_%s", (_rule, query, names, order) => {
  expect(matching(query, ...names)).toEqual(order);
});

it.each([
  ["harbuor", ["Harbour Map"]],
  ["hxrbxur", []],
  ["xarbour", []],
  ["hab", []],
  ["slipwxxs", ["Label The Slipways"]],
  ["harbuor harbor zz", []],
])("u7707a_a_typing_slip_still_names_a_thing: %s", (query, order) => {
  expect(near(query, name("Harbour Map"), name("Label The Slipways"))).toEqual(order);
});
