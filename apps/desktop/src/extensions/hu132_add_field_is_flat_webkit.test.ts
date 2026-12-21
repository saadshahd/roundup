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

/** What the field draws of its own: every edge's border width, its fill and its outline. */
const box = (element: Element) => {
  const style = getComputedStyle(element);

  return {
    border: [
      style.borderTopWidth,
      style.borderRightWidth,
      style.borderBottomWidth,
      style.borderLeftWidth,
    ].join(" "),
    fill: style.backgroundColor,
    outline: style.outlineStyle,
  };
};

it("hu132_the_add_field_draws_no_box_inside_its_composer", async () => {
  const page = await engine.newPage();

  await page.goto(new URL("/harness.html", server.resolvedUrls.local[0]).href);
  await page.waitForFunction(() => window.__fake !== undefined);
  await page.evaluate(() => {
    const fake = window.__fake;

    fake.app.handlers["rail.tree"] = () => [
      {
        id: "ext:/hum",
        name: "hum",
        parent: null,
        order: 0,
        kind: "extension",
        state: "running",
        health: null,
        panel: true,
      },
    ];
    fake.app.handlers["panel.read"] = () => ({
      dir: "/hum",
      render: "r1",
      panel: {
        root: "root",
        elements: {
          root: { kind: "stack", children: ["add", "key"] },
          add: { kind: "input", label: "Give hum a Todo", name: "title" },
          key: {
            kind: "button",
            label: "Add",
            action: { name: "add", args: {} },
          },
        },
      },
    });
    fake.app.emit({
      name: "rail.changed",
      actor: { kind: "user", id: "user", parent: null },
    });
  });
  await page.getByText("hum", { exact: true }).first().click();

  const field = page.getByLabel("Give hum a Todo");

  // The bundle may order the field's own sheet after the composer's: put it last, so only specificity decides.
  await page.evaluate(() => {
    for (const sheet of document.querySelectorAll(
      "style[data-vite-dev-id$='/ui/Field.css']",
    ))
      document.head.append(sheet);
  });
  await field.focus();
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Tab");

  expect(
    await field.evaluate((element) => element.matches(":focus-visible")),
  ).toBe(true);
  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- HU132 names the field's own border, fill and outline as its guard
  expect(await field.evaluate(box)).toEqual({
    border: "0px 0px 0px 0px",
    fill: "rgba(0, 0, 0, 0)",
    outline: "none",
  });
}, 60_000);
