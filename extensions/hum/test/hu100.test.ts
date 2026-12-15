import { describe, expect, it, vi } from "vitest";
import { createIntake, type Intake } from "../src/intake.ts";

type Issue = { number: number; title: string; body: string; url: string; author: { login: string; is_bot?: boolean } };

type Comment = { id: number; login: string; body: string };

/** The intake over a `gh` double that records its calls and answers from `issues`, `likes` and `comments`. */
const setup = (over: { on?: boolean; issues?: Issue[]; likes?: string[]; comments?: Comment[]; answer?: (id: number, text: string) => Promise<void>; onReadComments?: () => Promise<void>; onPostComment?: () => Promise<void> } = {}) => {
	const calls: string[][] = [];
	const filed: { title: string; body: string }[] = [];
	const answers: { id: number; text: string }[] = [];
	const comments = over.comments ?? [];
	let kept: Intake | undefined;
	let next = 100;

	const gh = async (args: readonly string[]): Promise<string> => {
		calls.push([...args]);

		if (args[0] === "api" && args[1] === "user") return "owner\n";

		if (args[0] === "issue") return JSON.stringify(over.issues ?? []);

		if (args[1]?.endsWith("/reactions")) return JSON.stringify(over.likes ?? []);

		if (args.includes("-f")) {
			await over.onPostComment?.();

			const id = next++;

			comments.push({ id, login: "owner", body: String(args[args.indexOf("-f") + 1]).slice(5) });

			return `${id}\n`;
		}

		await over.onReadComments?.();

		return comments.map((comment) => JSON.stringify(comment)).join("\n");
	};

	const build = () =>
		createIntake({
			gh,
			enabled: async () => over.on ?? true,
			readyLabel: "hum:ready",
			ownerLogins: [],
			load: async () => kept,
			save: async (state) => void (kept = structuredClone(state)),
			file: async (todo) => filed.push(todo) + 40,
			answer: async (id, text) => {
				await over.answer?.(id, text);
				answers.push({ id, text });
			},
			earlier: async () => [],
		});

	return { calls, filed, answers, comments, build };
};

const issue = (number: number, login = "owner", is_bot = false): Issue => ({ number, title: `Issue ${number}`, body: "Kind: fix", url: `https://github.com/o/r/issues/${number}`, author: { login, is_bot } });

describe("HU100", () => {
	it("hu100_intake_off_reads_no_issue", async () => {
		const { calls, filed, build } = setup({ on: false, issues: [issue(1)] });
		const intake = build();

		await intake.poll();
		await intake.read();

		expect(calls).toEqual([]);
		expect(filed).toEqual([]);
	});

	it("hu100_intake_lists_only_trusted_ready_issues", async () => {
		const { calls, filed, build } = setup({ issues: [issue(1), issue(2, "stranger"), issue(3, "loop[bot]", true)], likes: [] });

		await build().poll();

		expect(calls.find((call) => call[0] === "issue")).toContain("hum:ready");
		expect(filed.map((todo) => todo.title)).toEqual(["Issue 1"]);
	});

	it("hu100_a_loop_app_issue_the_owner_approved_is_trusted", async () => {
		const { filed, build } = setup({ issues: [issue(3, "loop[bot]", true)], likes: ["owner"] });

		await build().poll();

		expect(filed.map((todo) => todo.title)).toEqual(["Issue 3"]);
	});
});

describe("HU101", () => {
	it("hu101_a_ready_issue_becomes_one_owned_todo_linking_the_issue", async () => {
		const { filed, build } = setup({ issues: [issue(1)] });

		await build().poll();

		expect(filed).toEqual([{ title: "Issue 1", body: "https://github.com/o/r/issues/1\n\nKind: fix" }]);
	});

	it("hu101_a_second_poll_and_a_restart_make_no_second_todo", async () => {
		const { filed, build } = setup({ issues: [issue(1)] });

		await build().poll();
		await build().poll();
		await build().poll();

		expect(filed).toHaveLength(1);
	});

	it("hu101_overlapping_polls_make_no_second_todo", async () => {
		const { filed, build } = setup({ issues: [issue(1)] });
		const intake = build();

		await Promise.all([intake.poll(), intake.poll()]);

		expect(filed).toHaveLength(1);
	});

	it("hu101_the_pr_links_back_to_the_issue_and_the_todo", async () => {
		const { build } = setup({ issues: [issue(7)] });
		const intake = build();

		await intake.poll();

		expect(await intake.closes(41)).toBe("Closes #7");
		expect(await intake.closes(99)).toBeUndefined();
	});

	it("hu101_an_unlabelled_issue_leaves_its_todo", async () => {
		const { filed, build, calls } = setup({ issues: [issue(1)] });
		const intake = build();

		await intake.poll();
		calls.length = 0;
		await build().poll();

		expect(filed).toHaveLength(1);
		expect(calls.some((call) => call.includes("close") || call.includes("delete"))).toBe(false);
	});
});

describe("HU102", () => {
	const asked = async () => {
		const made = setup({ issues: [issue(1)] });
		const intake = made.build();

		await intake.poll();
		await intake.asked(41, "Which one?", ["a", "b"]);

		return { ...made, intake };
	};

	it("hu102_a_question_is_mirrored_once_to_the_issue", async () => {
		const { comments } = await asked();

		expect(comments.map((comment) => comment.body)).toEqual(["Which one?\n\n1. a\n2. b"]);
	});

	it("hu102_the_owners_issue_comment_answers_the_question", async () => {
		const { comments, answers, intake } = await asked();

		comments.push({ id: 500, login: "owner", body: "b please" });
		await intake.read();
		await intake.read();

		expect(answers).toEqual([{ id: 41, text: "b please" }]);
	});

	it("hu102_another_users_comment_answers_nothing", async () => {
		const { comments, answers, intake } = await asked();

		comments.push({ id: 500, login: "stranger", body: "b please" });
		await intake.read();

		expect(answers).toEqual([]);
	});

	it("hu102_an_answer_in_roundup_is_mirrored_and_not_read_back", async () => {
		const { comments, answers, intake } = await asked();

		await intake.answered(41, "a");
		await intake.answered(41, "a");
		await intake.read();

		expect(comments.map((comment) => comment.body)).toEqual(["Which one?\n\n1. a\n2. b", "a"]);
		expect(answers).toEqual([]);
	});

	it("hu102_an_answer_in_roundup_while_read_is_in_flight_applies_no_stale_comment", async () => {
		let inRead!: () => void;
		let resumeRead!: () => void;

		const reading = new Promise<void>((resolve) => {
			inRead = resolve;
		});

		const gate = new Promise<void>((resolve) => {
			resumeRead = resolve;
		});

		const made = setup({
			issues: [issue(1)],
			onReadComments: async () => {
				inRead();
				await gate;
			},
		});

		const intake = made.build();

		await intake.poll();
		await intake.asked(41, "Which one?", ["a", "b"]);
		made.comments.unshift({ id: 50, login: "owner", body: "earlier" });

		const read = intake.read();

		await reading;
		await intake.answered(41, "a");
		resumeRead();
		await read;

		expect(made.answers).toEqual([]);
	});

	it("hu102_an_answer_while_asked_is_in_flight_closes_the_question", async () => {
		let inPost!: () => void;
		let resumePost!: () => void;
		let firstPost = true;

		const posting = new Promise<void>((resolve) => {
			inPost = resolve;
		});

		const gate = new Promise<void>((resolve) => {
			resumePost = resolve;
		});

		const made = setup({
			issues: [issue(1)],
			onPostComment: async () => {
				if (!firstPost) return;

				firstPost = false;
				inPost();
				await gate;
			},
		});

		const intake = made.build();

		await intake.poll();

		const ask = intake.asked(41, "Which one?", ["a", "b"]);

		await posting;

		const answer = intake.answered(41, "a");

		resumePost();
		await Promise.all([ask, answer]);
		made.comments.push({ id: 500, login: "owner", body: "late" });
		await intake.read();

		expect(made.comments.map((comment) => comment.body)).toEqual(["Which one?\n\n1. a\n2. b", "a", "late"]);
		expect(made.answers).toEqual([]);
	});

	it("hu102_a_restart_applies_each_comment_once", async () => {
		const { comments, answers, intake, build } = await asked();

		comments.push({ id: 500, login: "owner", body: "b" });
		await intake.read();
		await build().read();

		expect(answers).toHaveLength(1);
	});

	it("hu102_a_hand_made_todo_touches_no_issue", async () => {
		const { calls, build } = setup();
		const intake = build();

		await intake.asked(5, "Which?", ["a"]);
		await intake.answered(5, "a");

		expect(calls).toEqual([]);
	});
});

describe("HU106", () => {
	const flaky = () => {
		let failing = true;

		return async () => {
			if (failing) {
				failing = false;
				throw new Error("the daemon is restarting");
			}
		};
	};

	const asked = async (answer: () => Promise<void>, issues = [issue(1)]) => {
		const made = setup({ issues, answer });
		const intake = made.build();

		await intake.poll();
		await intake.asked(41, "Which one?", []);
		vi.spyOn(console, "error").mockImplementation(() => undefined);

		return { ...made, intake };
	};

	it("hu106_a_failed_answer_is_retried_on_the_next_poll", async () => {
		const { comments, answers, intake } = await asked(flaky());

		comments.push({ id: 500, login: "owner", body: "b" });
		await intake.read();

		expect(answers).toEqual([]);

		await intake.read();

		expect(answers).toEqual([{ id: 41, text: "b" }]);
	});

	it("hu106_a_taken_answer_is_applied_once", async () => {
		const { comments, answers, intake, build } = await asked(flaky());

		comments.push({ id: 500, login: "owner", body: "b" });
		await intake.read();
		await intake.read();
		await intake.read();
		await build().read();

		expect(answers).toHaveLength(1);
	});

	it("hu106_a_failed_answer_stops_no_other_todo", async () => {
		const made = setup({ issues: [issue(1), issue(2)], answer: async (id) => (id === 41 ? Promise.reject(new Error("down")) : undefined) });
		const intake = made.build();

		vi.spyOn(console, "error").mockImplementation(() => undefined);
		await intake.poll();
		await intake.asked(41, "One?", []);
		await intake.asked(42, "Two?", []);
		made.comments.push({ id: 500, login: "owner", body: "x" });
		await intake.read();

		expect(made.answers).toEqual([{ id: 42, text: "x" }]);
	});
});
