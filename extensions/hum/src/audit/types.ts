import type { HistoryAsk } from "../../../../packages/contracts/generated/history/HistoryAsk";
import type { Type } from "../type.ts";

export type Place = "change" | "draft" | "find" | "none";

export type Row = { readonly ask: HistoryAsk; place: Place | undefined };

export type Pr = {
	readonly number: number;
	readonly createdAt: number;
	readonly mergedAt: number | undefined;
	readonly approved: boolean;
	readonly sentBack: number;
	readonly folders: readonly string[];
	readonly title: string | undefined;
};

export type Github = { readonly prs: ReadonlyMap<number, Pr>; readonly issues: ReadonlyMap<number, readonly number[]> };

export type Found = {
	readonly type: Type;
	readonly asks: number;
	readonly withPr: number | undefined;
	readonly merged: number | undefined;
	readonly landed: number | undefined;
	readonly times: Readonly<Record<string, readonly number[]>>;
	readonly issues: number;
	readonly examples: readonly { readonly title: string; readonly pr?: number }[];
};

export type Audit = {
	readonly types: readonly Found[];
	readonly placed: number;
	readonly fitNone: number;
	readonly tooLittle: boolean;
	readonly github: boolean;
	readonly unreadable: readonly { readonly engine: string; readonly count: number }[];
	readonly held: { readonly tried: number; readonly fit: number };
};
