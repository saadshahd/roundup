import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import {
  createServer,
  type IncomingMessage,
  type Server,
  type ServerResponse,
} from "node:http";
import type { AddressInfo } from "node:net";
import { extname, resolve } from "node:path";
import {
  devices,
  webkit,
  type Browser,
  type BrowserContext,
  type Page,
} from "playwright";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { viewedTerminal } from "../testing/viewFrames";
import FRAMES from "./fixtures/oe10-frames.json";

const page = resolve(
  process.cwd(),
  "../../crates",
  ["ru", "pd"].join(""),
  "page",
);

const TYPES = new Map([
  [".js", "text/javascript"],
  [".mjs", "text/javascript"],
  [".css", "text/css"],
  [".html", "text/html"],
  [".webmanifest", "application/manifest+json"],
  [".png", "image/png"],
]);

type Sent = { id?: string; name?: string; text?: string; cols?: number; rows?: number };

type Reply = typeof listing | { terminal: string; id?: string; name?: string };

type Call = { path: string; body: Sent };

const listing = {
  projects: [
    {
      project: "Home",
      waiting: [
        { id: "a", name: "Agent A", label: "Needs you", waited_ms: 60000 },
      ],
      working: 0,
    },
  ],
  last_answer: null,
};

class Fake {
  streams = new Set<ServerResponse>();
  up = true;
  terminal = "t1";
  calls: Call[] = [];
  marks = new Map<string, string>();
  server: Server = createServer((req, res) => void this.serve(req, res));

  async listen() {
    await new Promise<void>((done) => this.server.listen(0, "127.0.0.1", done));
    // SAFETY: listen(0, host) binds a TCP address, never a pipe.
    const address = this.server.address() as AddressInfo;

    return `http://127.0.0.1:${address.port}`;
  }

  opens() {
    return this.calls.filter((call) => call.path === "/api/open");
  }

  writes() {
    return this.calls
      .filter((call) => call.path === "/api/write")
      .map((call) => call.body);
  }

  keys(name: string) {
    return this.calls.filter(
      (call) => call.path === "/api/key" && call.body.name === name,
    ).length;
  }

  mark(terminal: string) {
    const known = this.marks.get(terminal) ?? randomUUID().slice(0, 8);
    this.marks.set(terminal, known);

    return known;
  }

  emit(event: string, data: string) {
    for (const stream of this.streams)
      stream.write(`event: ${event}\ndata: ${data}\n\n`);
  }

  draw(terminal: string, drawn = this.mark(terminal)) {
    this.emit(
      "output",
      JSON.stringify({
        id: terminal,
        data: Buffer.from(drawn).toString("base64"),
      }),
    );
  }

  drop() {
    for (const stream of this.streams) stream.end();
    this.streams.clear();
  }

  private json(res: ServerResponse, body: Reply) {
    res
      .writeHead(200, { "content-type": "application/json" })
      .end(JSON.stringify(body));
  }

  private async serve(req: IncomingMessage, res: ServerResponse) {
    const path = new URL(req.url ?? "/", "http://x").pathname;

    if (path === "/api/events") {
      if (!this.up) return void res.writeHead(503).end();
      res.writeHead(200, { "content-type": "text/event-stream" });
      res.write("retry: 200\n\n: open\n\n");
      this.streams.add(res);

      return;
    }

    if (path === "/api/list") return this.json(res, listing);

    if (path.startsWith("/api/")) {
      let text = "";

      for await (const chunk of req) text += chunk;
      const body: Sent = text ? JSON.parse(text) : {};
      this.calls.push({ path, body });

      if (path === "/api/open") {
        setTimeout(() => this.draw(this.terminal), 20);

        return this.json(res, { terminal: this.terminal });
      }

      if (path === "/api/start") {
        setTimeout(() => this.draw("t9"), 20);

        return this.json(res, {
          id: "n",
          name: "Started Agent",
          terminal: "t9",
        });
      }

      return void res.writeHead(204).end();
    }

    try {
      const name = path === "/" ? "/index.html" : path;
      const file = await readFile(resolve(page, `.${name}`));
      res
        .writeHead(200, {
          "content-type":
            TYPES.get(extname(name)) ?? "application/octet-stream",
        })
        .end(file);
    } catch {
      res.writeHead(404).end();
    }
  }
}

const contexts: BrowserContext[] = [];

let browser: Browser;

const fake = new Fake();

let base: string;

beforeAll(async () => {
  browser = await webkit.launch();
  base = await fake.listen();
}, 90_000);

afterEach(async () => {
  await Promise.all(contexts.splice(0).map((context) => context.close()));
  fake.up = true;
  fake.terminal = "t1";
  fake.calls = [];
  fake.drop();
});

afterAll(async () => {
  await browser?.close();
  await new Promise((done) => fake.server.close(done));
});

async function iphone(): Promise<Page> {
  const context = await browser.newContext({ ...devices["iPhone 15"] });
  contexts.push(context);
  const phone = await context.newPage();
  await phone.goto(base);

  return phone;
}

const screen = (phone: Page) => phone.locator(".xterm-rows").textContent();

const focused = (phone: Page) =>
  phone.evaluate(() => document.activeElement?.className ?? "");

const shown = (cells: string[]) =>
  cells
    .map((cell, col) => (cell.length > 1 && cell === cells[col - 1] ? "" : cell || " "))
    .join("")
    .trimEnd();

const text = (phone: Page, selector: string) =>
  phone.locator(selector).textContent();

async function openAgent(phone: Page) {
  await phone.locator("button.row").tap();
  await expect.poll(() => screen(phone)).toContain(fake.mark("t1"));
}

describe("the Phone page on an iPhone", () => {
  it(
    "ph5_a_tap_on_the_terminal_focuses_it_and_typing_reaches_it",
    { timeout: 60_000 },
    async () => {
      const phone = await iphone();
      await openAgent(phone);
      await phone.locator("#term").tap();
      expect(await focused(phone)).toContain("xterm-helper-textarea");
      const typed = "1";
      await phone.keyboard.type(typed);
      await expect.poll(() => fake.writes().length).toBe(1);
      expect(fake.writes()[0]?.text).toBe(typed);
    },
  );

  it(
    "ph4_the_open_terminal_follows_the_agent_to_its_new_terminal",
    { timeout: 60_000 },
    async () => {
      const phone = await iphone();
      await openAgent(phone);
      fake.terminal = "t2";
      fake.emit("moved", "{}");
      await expect.poll(() => fake.opens().length).toBe(2);
      await expect.poll(() => screen(phone)).toContain(fake.mark("t2"));
      expect(await screen(phone)).not.toContain(fake.mark("t1"));
    },
  );

  it(
    "ph4_a_reconnect_opens_the_terminal_again_with_its_screen",
    { timeout: 60_000 },
    async () => {
      const phone = await iphone();
      await openAgent(phone);
      fake.drop();
      await expect
        .poll(() => fake.opens().map((call) => call.body.id))
        .toEqual(["a", "a"]);
      await expect.poll(() => screen(phone)).toContain(fake.mark("t1"));
    },
  );

  it.each(Object.entries(FRAMES))(
    "oe10_the_page_paints_every_row_and_cell_of_the_daemons_%s_frames",
    { timeout: 60_000 },
    async (_name, steps) => {
      const phone = await iphone();
      const rows = async () => (await phone.locator(".xterm-rows > div").allTextContents()).map((row) => row.trimEnd());
      await openAgent(phone);

      for (const { frame, cells } of steps) {
        fake.draw("t1", frame);
        await expect.poll(rows).toEqual(cells.map(shown));
      }
    },
  );

  it(
    "oe10_the_terminal_takes_the_size_of_its_view_and_a_reconnect_asks_for_the_phones_own",
    { timeout: 60_000 },
    async () => {
      const phone = await iphone();
      const rows = () => phone.locator(".xterm-rows > div").allTextContents();
      const lines = ["one", "two", "three", "four", "five"];
      await openAgent(phone);
      fake.draw("t1", viewedTerminal("t1", { cols: 90, rows: 5, lines }).frame());
      await expect.poll(rows).toEqual(lines);
      fake.drop();
      await expect.poll(() => fake.opens().length).toBe(2);
      expect(fake.opens()[1]).toEqual(fake.opens()[0]);
      expect(fake.opens()[0]?.body.rows).toBeGreaterThan(5);
    },
  );

  it(
    "ph5_the_terminal_view_says_reconnecting_while_the_connection_is_down",
    { timeout: 60_000 },
    async () => {
      const phone = await iphone();
      await openAgent(phone);
      expect(await text(phone, "#link")).toBe("");
      fake.up = false;
      fake.drop();
      await expect.poll(() => text(phone, "#link")).not.toBe("");
      expect(await phone.locator("#term").isVisible()).toBe(true);
      fake.up = true;
      await expect.poll(() => text(phone, "#link")).toBe("");
    },
  );

  it(
    "ph6_only_an_answer_turns_mark_done_into_next_and_keys_leave_the_buttons_alone",
    { timeout: 60_000 },
    async () => {
      const phone = await iphone();
      await openAgent(phone);
      await phone.locator("#term").tap();

      const key = (name: string) =>
        phone.locator(`.keys button[aria-label="${name}"]`).click();

      const before = await text(phone, "#done");

      await key("Down");
      await expect.poll(() => fake.keys("Down")).toBe(1);
      expect(await text(phone, "#done")).toBe(before);
      expect(await focused(phone)).toContain("xterm-helper-textarea");
      await key("Enter");
      await expect.poll(() => text(phone, "#done")).not.toBe(before);
    },
  );

  it(
    "ph7_a_started_agent_opens_with_its_name_as_the_title",
    { timeout: 60_000 },
    async () => {
      const phone = await iphone();
      await phone.getByRole("button", { name: "Start" }).tap();
      await phone.locator("textarea").fill("fix the build");
      await phone.locator("button.send").tap();
      await expect.poll(() => text(phone, "#title")).not.toBe("");
    },
  );
});
