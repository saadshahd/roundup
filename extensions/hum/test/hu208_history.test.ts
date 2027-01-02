import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { register } from "../src/index.ts";
import { fakeDollar, type Dollar } from "./dollar.ts";

type Click = (dollar: Dollar, frame: { action: string; args: object }) => Promise<void>;

const refused = () => Promise.reject(Object.assign(new Error("hum is not granted the history capability"), { code: "forbidden" }));

const press = async (granted: readonly string[]) => {
	const base = fakeDollar();
	const models = { choose: refused, list: async () => ({ engines: [] }) };
	const history = { read: granted.includes("history") ? async () => ({ asks: [], engines: [] }) : refused };

	// SAFETY: like the runner's `$`, this answers every name; only `history` and `models` are not in the fake.
	const $ = new Proxy(base, { get: (target, name) => (name === "history" ? history : name === "models" ? models : target[name as keyof Dollar]) });
	const shown: Panel[] = [];
	let click: Click | undefined;

	// SAFETY: hum's `on` is overloaded by event; the fake keeps the click hook and records what `show` draws.
	const on = Object.assign((event: string, hook: Click) => (event === "click" && (click = hook), {}), { show: async (panel: Panel) => void shown.push(panel) }) as never;

	register(on, { granted }, $);
	await click?.($, { action: "hum.types-of-work", args: {} });

	return JSON.stringify(shown.at(-1));
};

describe("hu208_history_not_allowed_has_no_button", () => {
	it("opens the page that asks for the permission when the Daemon would refuse history", async () => {
		const page = await press([]);

		expect(page).toContain("Allow Hum to read past sessions in its settings first.");
		expect(page).not.toContain("Read this Project");
	});

	it("opens the normal page once history is allowed", async () => {
		const page = await press(["history"]);

		expect(page).toContain("Read this Project");
		expect(page).not.toContain("Allow Hum to read");
	});
});
