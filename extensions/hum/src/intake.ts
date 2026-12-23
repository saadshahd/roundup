import * as z from "zod";

export type Gh = (args: readonly string[]) => Promise<string>;

type Link = {
	readonly issue: number;
	readonly todo: number;
	open?: { readonly after: number };
	applied: number;
	posted: number[];
};

export type Intake = { readonly links: Record<string, Link> };

export type IntakeHost = {
	readonly gh: Gh;
	readonly enabled: () => Promise<boolean>;
	readonly readyLabel: string;
	readonly ownerLogins: readonly string[];
	readonly load: () => Promise<Intake | undefined>;
	readonly save: (state: Intake) => Promise<void>;
	readonly file: (todo: { readonly title: string; readonly body: string }) => Promise<number>;
	readonly answer: (id: number, text: string) => Promise<void>;
	readonly earlier: () => Promise<readonly { readonly id: number; readonly body: string }[]>;
};

const links = (body: string, issue: Listed): boolean => body.split("\n", 1)[0]?.trim() === issue.url;

const Listed = z.object({ number: z.number(), title: z.string(), body: z.string(), url: z.string(), author: z.object({ login: z.string(), is_bot: z.boolean().optional() }) });

type Listed = z.infer<typeof Listed>;

const Comment = z.object({ id: z.number(), login: z.string(), body: z.string() });

export const createIntake = (host: IntakeHost) => {
	let state: Promise<Intake> | undefined;
	let polling: Promise<void> | undefined;
	const asking = new Map<number, Promise<void>>();
	const loaded = (): Promise<Intake> => (state ??= host.load().then((kept) => kept ?? { links: {} }));
	const keep = async (): Promise<void> => host.save(await loaded());

	const owners = async (): Promise<readonly string[]> => (host.ownerLogins.length > 0 ? host.ownerLogins : [(await host.gh(["api", "user", "--jq", ".login"])).trim()]);

	const trusted = async (issue: Listed, by: readonly string[]): Promise<boolean> => {
		if (by.includes(issue.author.login)) return true;

		if (issue.author.is_bot !== true) return false;

		const reacted = z.array(z.string()).parse(JSON.parse(await host.gh(["api", `repos/{owner}/{repo}/issues/${issue.number}/reactions`, "--jq", '[.[] | select(.content == "+1") | .user.login]'])));

		return reacted.some((login) => by.includes(login));
	};

	const post = async (link: Link, body: string): Promise<void> => {
		const id = Number((await host.gh(["api", `repos/{owner}/{repo}/issues/${link.issue}/comments`, "-f", `body=${body}`, "--jq", ".id"])).trim());

		link.posted.push(id);
		await keep();
	};

	const byTodo = async (id: number): Promise<Link | undefined> => Object.values((await loaded()).links).find((link) => link.todo === id);

	const pollOnce = async (): Promise<void> => {
		if (!(await host.enabled())) return;

		const by = await owners();
		const listed = z.array(Listed).parse(JSON.parse(await host.gh(["issue", "list", "--label", host.readyLabel, "--state", "open", "--limit", "100", "--json", "number,title,body,url,author"])));
		const { links: seen } = await loaded();
		let earlier: Awaited<ReturnType<IntakeHost["earlier"]>> | undefined;

		for (const issue of listed) {
			if (seen[issue.url] !== undefined || !(await trusted(issue, by))) continue;

			earlier ??= await host.earlier();

			const existing = earlier.find((todo) => links(todo.body, issue));

			if (existing !== undefined) {
				seen[issue.url] = { issue: issue.number, todo: existing.id, applied: 0, posted: [] };
				await keep();

				continue;
			}

			const todo = await host.file({ title: issue.title, body: `${issue.url}\n\n${issue.body}`.trim() });

			seen[issue.url] = { issue: issue.number, todo, applied: 0, posted: [] };
			await keep();
		}
	};

	return {
		poll: (): Promise<void> => {
			if (polling !== undefined) return polling;

			const run = pollOnce().finally(() => {
				polling = undefined;
			});

			polling = run;

			return run;
		},

		asked: (id: number, text: string, choices: readonly string[]): Promise<void> => {
			const previous = asking.get(id);

			const run = (previous ? previous.catch(() => undefined) : Promise.resolve())
				.then(async () => {
					const link = await byTodo(id);

					if (link === undefined || !(await host.enabled())) return;

					const list = choices.map((choice, at) => `${at + 1}. ${choice}`).join("\n");

					await post(link, list === "" ? text : `${text}\n\n${list}`);
					link.open = { after: link.posted[link.posted.length - 1] ?? 0 };
					await keep();
				})
				.finally(() => {
					if (asking.get(id) === run) asking.delete(id);
				});

			asking.set(id, run);

			return run;
		},

		answered: async (id: number, text: string): Promise<void> => {
			await asking.get(id)?.catch(() => undefined);

			if (!(await host.enabled())) return;

			const link = await byTodo(id);

			if (link?.open === undefined) return;

			delete link.open;
			await keep();
			await post(link, text);
		},

		read: async (): Promise<void> => {
			if (!(await host.enabled())) return;

			const by = await owners();

			for (const link of Object.values((await loaded()).links)) {
				if (link.open === undefined) continue;

				const lines = await host.gh(["api", `repos/{owner}/{repo}/issues/${link.issue}/comments`, "--paginate", "--jq", ".[] | {id, login: .user.login, body}"]);

				if (link.open === undefined) continue;

				const comments = lines.split("\n").filter((line) => line.trim() !== "").map((line) => Comment.parse(JSON.parse(line)));
				const { open, applied } = link;
				const answer = comments.find((comment) => comment.id > Math.max(open.after, applied) && !link.posted.includes(comment.id) && by.includes(comment.login));

				if (answer === undefined) continue;

				link.applied = answer.id;
				delete link.open;
				await keep();

				try {
					await host.answer(link.todo, answer.body);
				} catch (error) {
					link.applied = applied;
					link.open = open;
					await keep();
					console.error("hum intake:", error);
				}
			}
		},

		closes: async (id: number): Promise<string | undefined> => {
			const link = await byTodo(id);

			return link === undefined ? undefined : `Closes #${link.issue}`;
		},
	};
};

export const pollEvery = (ms: number, tick: () => Promise<void>): void => {
	let running = false;

	const run = (): void => {
		if (running) return;

		running = true;
		void tick()
			.catch((error: Error) => console.error("hum intake:", error))
			.finally(() => {
				running = false;
			});
	};

	setInterval(run, ms).unref();
	run();
};
