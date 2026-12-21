import { webkit, type Browser } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";
import { appServer, type AppServer } from "../testing/appServer";

let server: AppServer;

let engine: Browser;

beforeAll(async () => {
  server = await appServer();
  engine = await webkit.launch();
}, 90_000);

afterAll(async () => {
  await engine?.close();
  await server?.close();
});

const LADDER = ["Talk", "Plan", "Build", "Check", "Review", "Land"];

const TRACKS = [
  { steps: LADDER, at: 2, label: "Agent" },
  { steps: LADDER, at: 5, label: "stuck" },
  { steps: ["Besprechung", "Planung", "Umsetzung", "Überprüfung", "Begutachtung", "Zusammenführung"], at: 3, label: "Wartet auf dich" },
  { steps: ["Talk", "Waiting for review"], at: 0, label: "Agent" },
  { steps: ["Talk", "Plan", "Draft", "Build", "Check", "Fix", "Review", "Approve", "Land", "Observe"], at: 6, label: "Agent" },
  { steps: ["相談", "計画", "構築", "確認", "レビュー", "反映"], at: 4, label: "エージェント" },
  { steps: ["Talk", "Donaudampfschifffahrtsgesellschaftskapitän", "Land"], at: 1, label: "Agent" },
];

const WIDTHS = [160, 220, 320, 640];

type Track = (typeof TRACKS)[number];

const show = (tracks: Track[]) => {
  const fake = window.__fake;

  const drawn = tracks.map((track, at) => [
    `t${at}`,
    {
      kind: "step-track",
      ...track,
      passed: [],
      tone: "accent",
      actions: track.steps.map((_step, index) => index % 2 === 0 ? { name: "open", args: {}, open: { agent: "a1" } } : null),
    },
  ] as const);

  fake.app.handlers["rail.tree"] = () => [
    { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true },
  ];
  fake.app.handlers["panel.read"] = () => ({
    dir: "/hum",
    render: "r1",
    panel: { root: "root", elements: { root: { kind: "stack", children: drawn.map(([id]) => id) }, ...Object.fromEntries(drawn) } },
  });
  fake.app.emit({ name: "rail.changed", actor: { kind: "user", id: "user", parent: null } });
};

const collisions = (width: number): string[] =>
  [...document.querySelectorAll<HTMLElement>(".panel-steps")].flatMap(track => {
    track.style.width = `${width}px`;

    const edge = track.getBoundingClientRect().right;

    const steps = [...track.querySelectorAll("li")].map(step => {
      const range = document.createRange();

      range.selectNodeContents(step);

      return { name: `${width}: ${step.textContent}`, box: step.getBoundingClientRect(), words: [...range.getClientRects()].filter(rect => rect.width > 0) };
    });

    const outside = steps.filter(({ box, words }) => box.right > edge + 1 || words.length === 0 || words.some(rect => rect.left < box.left - 1 || rect.right > box.right + 1 || rect.bottom > box.bottom + 1));

    const meets = (one: DOMRect, other: DOMRect) => one.left < other.right + 2 && other.left < one.right + 2 && one.top < other.bottom && other.top < one.bottom;

    const touching = steps.flatMap((one, index) => steps.slice(index + 1).flatMap(other =>
      one.words.some(a => other.words.some(b => meets(a, b))) ? [`${one.name} | ${other.name}`] : []));

    return [...outside.map(({ name }) => `${name} leaves its segment`), ...touching];
  });

it("hu133_no_two_step_labels_overlap", async () => {
  const page = await engine.newPage();

  await page.goto(new URL("/harness.html", server.resolvedUrls.local[0]).href);
  await page.waitForFunction(() => window.__fake !== undefined);
  await page.evaluate(show, TRACKS);
  await page.getByText("hum", { exact: true }).first().click();
  await page.locator(".panel-steps").nth(TRACKS.length - 1).waitFor();

  const found: string[] = [];

  for (const width of WIDTHS) found.push(...await page.evaluate(collisions, width));

  expect(found).toEqual([]);
}, 60_000);
