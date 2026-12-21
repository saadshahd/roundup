import * as z from "zod";
import type { Host } from "./host.ts";
import type { Proof } from "./saved.ts";
import { PROOF_MARK } from "./steps.ts";

const ProofJson = z.object({ check: z.string(), commit: z.string(), files: z.record(z.string(), z.string()) });

export const recalled = async (host: Host, id: number): Promise<Proof | undefined> => {
	const kept = (await host.comments(id)).filter((comment) => comment.body.startsWith(PROOF_MARK)).at(-1);

	if (kept === undefined) return undefined;

	try {
		const parsed = ProofJson.safeParse(JSON.parse(kept.body.slice(PROOF_MARK.length)));

		return parsed.success ? parsed.data : undefined;
	} catch {
		return undefined;
	}
};
