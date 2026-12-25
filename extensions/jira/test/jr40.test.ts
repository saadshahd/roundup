import { describe, expect, it } from "vitest";
import { environment } from "../stand-in/environment.ts";
import { jiraOf, writing } from "./site.ts";

describe("JR40", () => {
	it("jr40_the_stand_in_answers_every_call_the_extension_makes", async () => {
		const site = writing();
		const asked: string[] = [];

		const jira = jiraOf((to, init) => {
			asked.push(`${(init.method ?? "GET").toLowerCase()} ${new URL(to).pathname}`);

			return site(to, init);
		});

		await jira.read();
		await jira.move("A-1", "Doing");
		await jira.add(["B-1"]);
		await jira.view("A-1");
		await jira.comment("A-1", "Seen");

		const answered = environment.routes.map(({ method, endpoint }) => new RegExp(`^${method} /${endpoint.replace(":key", "[^/]+")}$`));

		expect(asked.length).toBeGreaterThan(8);
		expect(asked.filter((call) => !answered.some((route) => route.test(call)))).toEqual([]);
	});
});
