import { read, type Reads } from "./read.ts";
import { groupsOf, littleOf } from "./group.ts";
import { heldOut, tried } from "./trial.ts";
import type { Audit, Github, Row } from "./types.ts";

const count = (rows: readonly Row[], github: Github | undefined): Omit<Audit, "unreadable"> => {
	const { held, kept } = heldOut(rows);
	const { types, placed } = groupsOf(kept, github);
	const tooLittle = types.length === 0;
	const found = tooLittle ? [littleOf(placed, github)] : types;
	const inTypes = types.reduce((sum, one) => sum + one.asks, 0);

	return { types: found, placed, fitNone: tooLittle ? 0 : placed - inTypes, tooLittle, github: github !== undefined, held: tried(held, found, github) };
};

export const audit = async (reads: Reads): Promise<Audit> => {
	const { rows, github, engines } = await read(reads);

	return { ...count(rows, github), unreadable: engines.filter((one) => one.unreadable > 0).map((one) => ({ engine: one.engine, count: one.unreadable })) };
};
