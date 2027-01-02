import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { expect, it } from "vitest";
import { appServer } from "../testing/appServer";
import { agentBrowserExecutable } from "../testing/chromePage";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import type { FileComparison } from "@contracts/agent/FileComparison";

const exec = promisify(execFile);

const SIZE = { wide: 1512, height: 950 };

const file = (path: string): ChangedFile => ({ path, status: "modified", line: 1, counts: { added: 3, removed: 2 }, blob: null });

const text = (revision: string, body: string) => ({ kind: "text", revision, text: body }) as const;

const body = (tag: string) => Array.from({ length: 30 }, (_, n) => "  const value" + n + " = " + n + (n === 5 || n === 21 ? tag : "") + ";").join("\n") + "\n";

const COMPARISON: FileComparison = { base: "base", oldPath: "", newPath: "", status: "modified", old: text("o", body("")), new: text("n", body(" + 1")) };

const FOURTEEN = Array.from({ length: 14 }, (_, n) => file("crates/module-" + String(n + 1).padStart(2, "0") + "/src/lib.rs"));

type Group = { repo: string; checkout: string; branch: string; base: string; base_commit: string; files: ChangedFile[] };

const DRAWN = "!!document.querySelector('diffs-container')?.shadowRoot?.querySelector('[data-line]')";

const OPENS = 10;

const reopen = async (mode: "done" | "slow") => {
  const server = await appServer();
  const session = "changes-reopen-" + process.pid + "-" + mode;
  const browser = async (...args: string[]) => (await exec(agentBrowserExecutable, ["--session", session, "--json", ...args], { maxBuffer: 8 * 1024 * 1024, timeout: 60_000 })).stdout;

  const read = async <T,>(expression: string, timeout = 60_000): Promise<T> => {
    // SAFETY: agent-browser wraps these constant DOM expressions in its JSON envelope.
    const result = JSON.parse((await exec(agentBrowserExecutable, ["--session", session, "--json", "eval", expression], { maxBuffer: 8 * 1024 * 1024, timeout })).stdout) as { success: boolean; data: { result: T }; error?: string };

    if (!result.success) throw new Error(result.error);

    return result.data.result;
  };

  const until = (expression: string) => browser("wait", "--fn", expression);

  const calls: number[] = [];
  const groups: Group[] = [{ repo: "/p/transform-education", checkout: "/p/transform-education", branch: "main", base: "main", base_commit: "1111111", files: FOURTEEN }];

  try {
    await browser("open", new URL("/src/changes/u2540.html", server.resolvedUrls.local[0] ?? "").href);
    await browser("set", "media", "dark");
    await browser("set", "viewport", String(SIZE.wide), String(SIZE.height));
    await until("!!window.__fake && !!document.querySelector('.changes-icon')");
    await read(`(() => {
      const handlers = window.__fake.app.handlers;

      handlers["agent.ownedChanges"] = () => ({ groups: ${JSON.stringify(groups)} });
      handlers["agent.changedFiles"] = () => ({ files: ${JSON.stringify(FOURTEEN)} });
      window.__compareFileCalls = 0;
      handlers["agent.compareFile"] = ({ path }) => {
        window.__compareFileCalls += 1;
        if (${JSON.stringify(mode)} === "slow") return new Promise(() => {});

        return { ...${JSON.stringify(COMPARISON)}, oldPath: path, newPath: path };
      };
      window.__fake.setStatus("agent-1", "idle", "ready");

      return window.__worktrees.refresh("agent-1").then(() => true);
    })()`);
    await until("!!document.querySelector('.changes-icon')");

    for (let open = 1; open <= OPENS; open++) {
      try {
        await browser("click", ".rail-row[data-id=\"agent-1\"] .changes-icon");
        await until("!!document.querySelector('.changes-view .changes-side [data-key]')");

        if (mode === "done") await until(DRAWN);

        await read("window.__checks()");
        calls.push(await read<number>("window.__compareFileCalls"));
        await browser("press", "Escape");
        await until("!document.querySelector('.changes-view')");
      } catch (error) {
        throw new Error("open " + open + " of " + OPENS + " (compareFile " + mode + ") did not answer: " + String(error));
      }
    }

    expect(calls.length).toBe(OPENS);
    const first = calls[0] ?? 0;
    const perOpen = calls.map((total, index) => total - (calls[index - 1] ?? 0));

    expect(Math.max(...perOpen)).toBeLessThanOrEqual(Math.max(first, 1));
  } finally {
    await browser("close").catch(() => undefined);
    await server.close();
  }
};

it("u7924a_the_changes_view_reopens_ten_times_in_one_page_and_the_page_keeps_answering", async () => {
  await reopen("done");
  await reopen("slow");
}, 300_000);
