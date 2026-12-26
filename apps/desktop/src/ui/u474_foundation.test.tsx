import { readdirSync, readFileSync } from "node:fs";
import { parse } from "@babel/parser";
import { traverseFast, isJSXElement } from "@babel/types";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, expect, it } from "vitest";
import { u474Fixture } from "./u474Fixture";
import { CHORDS, ariaChord, type ChordName } from "../keys/chords";
import { saveAppSettings } from "../settings/preferences";
import { useBrowserStorage } from "../state/storage";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";
import { IconButton } from "./IconButton";
import { App } from "../App";
import { fakeEmulators } from "../terminal/paneHarness";
import { showShelfTab } from "../testing/shelfTabs";
import { padHandlers } from "../testing/stores";
import { padReadStorage } from "../pads/padRead";
import { rowOf } from "../rail/railFixture";
import { createFakeApp } from "../testing/fakeApp";
import { agent, door } from "../testing/nodes";

afterEach(cleanup);

beforeEach(async () => { await saveAppSettings({ iconNames: "always" }); });

const u474_icon_button_requires_a_name = () => {
  const named = <IconButton aria-label="Close Project">×</IconButton>;
  // @ts-expect-error An icon alone is not an accessible name.
  const unnamed = <IconButton>×</IconButton>;

  return [named, unnamed];
};

void u474_icon_button_requires_a_name;

const rawIconOwners = new Map([
  ["drawer/DrawerHost.tsx:{copy.close}", "#1997 close Drawer"],
  ["header/ProjectTab.tsx:{copy.closeProject(props.tab.name)}", "#1605 close Project"],
  ["header/Strip.tsx:{copy.hiddenAttention(hidden().count, MARKS[hidden().mark].label.toLowerCase(), side)}", "#1605 hidden attention edge (single count paints marks only)"],
  ["header/Strip.tsx:{copy.openAFolder}", "#1605 add Project"],
  ["rail/RailRow.tsx:{copy.collapse}", "#1607 collapse Workstream"],
  ["rail/RailRow.tsx:{props.doorFailure ? copy.retryDoor : copy.startDoor}", "#1607 start/retry Door (label hidden in compact rows)"],
  ["rail/rowWaits.tsx:{copy.waitsChip(count())}", "#12404 approved row: the wait chip is its icon"],
  ["rail/UnsentNotes.tsx:{copy.unsentName(count(), name())}", "#12404 approved row: unsent notes are their icon"],
  ["rail/RowIcons.tsx:{props.label}", "#1607 clear/stop/open folder/open editor via RowIcon"],
  ["pads/Walk.tsx:{props.label}", "#8081 walk edge arrow (strip reveals it on hover)"],
  ["pads/PadDrawer.tsx:{copy.makeYours}", "#1988 cancelled: make yours"],
  ["pads/PadDrawer.tsx:{copy.openOwner}", "#1988 cancelled: open owner"],
  ["pads/PadDrawer.tsx:{copy.exportMd}", "#1988 cancelled: export"],
  ["pads/PadDrawer.tsx:{copy.delete}", "#1988 cancelled: delete"],
  ["pads/Pads.tsx:{copy.makePadYours(pad.name)}", "#1988 cancelled: make yours"],
  ["settings/EnginesSettings.tsx:{copy.enginesMove(rowOf(engine).label)}", "engine order drag handle (Sortable handleRef)"],
]);

it("u477_app_has_no_raw_icon_only_buttons", () => {
  const unowned: string[] = [];

  for (const file of readdirSync("src", { recursive: true }).map(String).filter(file => file.endsWith(".tsx") && !/test|Fixture/.test(file)).sort()) {
    if (file === "ui/IconButton.tsx") continue;

    const source = readFileSync(`src/${file}`, "utf8");

    traverseFast(parse(source, { sourceType: "module", plugins: ["jsx", "typescript"] }), (node) => {
      if (!isJSXElement(node) || node.openingElement.name.type !== "JSXIdentifier" || node.openingElement.name.name !== "button") return;

      const attributes = node.openingElement.attributes;
      const label = attributes.find(attribute => attribute.type === "JSXAttribute" && attribute.name.name === "aria-label");
      const key = `${file}:${label?.type === "JSXAttribute" && label.value ? source.slice(label.value.start!, label.value.end!) : "unnamed"}`;
      const owner = rawIconOwners.get(key);
      const iconKind = attributes.some(attribute => attribute.type === "JSXAttribute" && attribute.name.name === "data-button" && attribute.value?.type === "StringLiteral" && attribute.value.value === "icon");
      const painted = node.children.filter(child => child.type !== "JSXText" || child.value.trim());
      const glyphsOnly = painted.length > 0 && painted.every(child => isJSXElement(child) && child.openingElement.name.type === "JSXIdentifier" && /Icon$|Mark$|Glyph$|^ListFilter$/.test(child.openingElement.name.name));

      if ((iconKind || glyphsOnly) && !owner) unowned.push(`${file}:${node.loc?.start.line} ${key}`);
    });
  }

  expect(unowned).toEqual([]);
});

it.each([["icon", "hover"], ["icon", "focus"], ["tip", "hover"], ["tip", "focus"]])("u2570b_unkeyed_tooltips_keep_their_content_%s_%s", async (wrapper, input) => {
  render(() => wrapper === "icon"
    ? <IconButton aria-label={copy.minimise}>−</IconButton>
    : <Tip kind="changing" text={copy.openFolder}>{(trigger) => <button {...trigger()} aria-label={copy.openFolder}>folder</button>}</Tip>);
  const button = screen.getByRole("button", { name: wrapper === "icon" ? copy.minimise : copy.openFolder });

  if (input === "hover") fireEvent.pointerEnter(button, { pointerType: "mouse" });
  else { fireEvent.keyDown(document, { key: "Tab" }); button.focus(); }

  const tip = await screen.findByRole("tooltip");

  expect(tip.textContent).toBe(wrapper === "icon" ? copy.minimise : copy.openFolder);
  expect(tip.querySelector("kbd")).toBeNull();
  expect(button.getAttribute("aria-describedby")).toBe(tip.id);

  if (input === "hover") fireEvent.pointerLeave(button, { pointerType: "mouse", clientX: 900, clientY: 900 });
  else button.blur();

  await waitFor(() => expect(screen.queryByRole("tooltip")).toBeNull());
  expect(button.getAttribute("aria-describedby")).toBe(tip.id);
});

it("u5247_icon_button_reads_its_key_by_name", async () => {
  render(() => <><IconButton aria-label="Maximise" action="shelf.maximise">+</IconButton><IconButton aria-label="Nothing">-</IconButton></>);
  const button = screen.getByRole("button", { name: "Maximise" });
  const maximise = CHORDS["shelf.maximise"].keys;

  fireEvent.keyDown(document, { key: "Tab" });
  button.focus();
  const tip = await screen.findByRole("tooltip");

  expect([...tip.querySelectorAll("kbd")].map((key) => key.textContent).join("")).toBe(maximise);
  expect(button.getAttribute("aria-keyshortcuts")).toBe(ariaChord(CHORDS["shelf.maximise"]));
  expect(button.hasAttribute("action")).toBe(false);
  expect(screen.getByRole("button", { name: "Nothing" }).hasAttribute("aria-keyshortcuts")).toBe(false);
});

it("u5247_a_rebound_key_shows_everywhere", async () => {
  render(() => <IconButton aria-label="Capture" action="todo.capture">+</IconButton>);
  const button = screen.getByRole("button", { name: "Capture" });
  const chips = () => [...screen.getByRole("tooltip").querySelectorAll("kbd")].map((key) => key.textContent).join("");

  fireEvent.keyDown(document, { key: "Tab" });
  button.focus();
  await screen.findByRole("tooltip");
  const before = button.getAttribute("aria-keyshortcuts");
  await saveAppSettings({ quickAdd: "ctrl+shift+KeyY" });

  await waitFor(() => expect(button.getAttribute("aria-keyshortcuts")).toBe("Control+Shift+Y"));
  expect(before).not.toBe("Control+Shift+Y");
  expect(chips()).toBe(CHORDS["todo.capture"].keys);
});

const mountOwners = async () => {
  await import("../todos/Todos");
  const app = createFakeApp();

  app.opened.project = { name: "p", path: "/p" };
  padReadStorage("/p").write({});
  app.handlers["rail.tree"] = () => [door("w", "idle", "idle", { name: "lead" }), agent("a", "idle", "x", { parent: "w" })];
  app.handlers["agent.spawn"] = () => agent("b", "idle", "x", { parent: "w" });
  Object.assign(app.handlers, padHandlers({ pads: [{ incarnation: "fixture-1", name: "notes", text: "", updated_at: 0, revision: 1, home: "w", creator: { kind: "user" as const, id: "you", parent: null }, visibility: "shown" as const }], history: [] }, () => {}));
  render(() => <App prepareIdle={open => { open.showView("workstreams"); }} app={app} reducedMotion={() => false} clock={() => 0} createEmulator={fakeEmulators().factory} />);
  fireEvent.click(await waitFor(() => document.querySelector<HTMLElement>('.rail-row[data-id="w"]') ?? Promise.reject(new Error("no row"))));
  await waitFor(() => rowOf("a"));

  return app;
};

const shelfButton = async (name: string) => {
  showShelfTab("Todos");

  return within(document.querySelector<HTMLElement>(".shelf")!).findByLabelText(name, { selector: "button" });
};

const pressOf = (shortcut: string, target: Element) => {
  const parts = shortcut.split("+");
  const code = parts.at(-1)!;

  return fireEvent.keyDown(target, {
    code: /^[A-Z]$/.test(code) ? `Key${code}` : code, key: code.length > 1 ? code : code.toLowerCase(),
    ctrlKey: parts.includes("Control"), altKey: parts.includes("Alt"), metaKey: parts.includes("Meta"), shiftKey: parts.includes("Shift"),
  });
};

const owners: [string, ChordName, () => Promise<HTMLElement>, (app: Awaited<ReturnType<typeof mountOwners>>) => string][] = [
  ["Layout shelf.maximise", "shelf.maximise", () => shelfButton("Maximise"), () => String(screen.queryByLabelText("Restore", { selector: "button" }) !== null)],
  ["Layout shelf.close", "shelf.close", () => shelfButton("Close the Bench"), () => String(document.querySelector<HTMLElement>(".window")!.dataset["shelf"])],
  ["Todos todo.triage-enter", "todo.triage-enter", () => shelfButton("Triage"), () => String(screen.getByLabelText("Triage", { selector: "button" }).getAttribute("aria-pressed"))],
];

it.each(owners)("u5247a_every_named_icon_button_key_runs_its_action: %s", async (_owner, name, find, observe) => {
  const row = CHORDS[name];

  const run = async (how: "click" | "press") => {
    cleanup();
    useBrowserStorage(localStorage);
    localStorage.clear();
    const app = await mountOwners();
    const button = await find();
    button.focus();
    await waitFor(() => expect(button.getAttribute("aria-keyshortcuts"), "shown key").toBe(ariaChord(row)));
    const shortcut = button.getAttribute("aria-keyshortcuts");
    const before = observe(app);

    if (how === "click") fireEvent.click(button);
    else pressOf(shortcut!, button);
    await waitFor(() => expect(observe(app)).not.toBe(before), { timeout: 2000 });

    return [before, observe(app)];
  };

  const clicked = await run("click");
  const pressed = await run("press");

  expect(clicked[1]).not.toBe(clicked[0]);
  expect(pressed).toEqual(clicked);
});

it("u477_icon_button_preserves_button_props", () => {
  render(u474Fixture);
  const button = screen.getByRole("button", { name: "Open Project" });

  expect(button.dataset.refConnected).toBe("true");
  expect(button.dataset.fixture).toBe("ordinary");
  expect(button.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(button);
  flush();
  expect(Number(screen.getByLabelText("Actions taken").textContent)).toBe(1);
});

it("u477_icon_button_preserves_bound_click_handler", () => {
  render(u474Fixture);
  fireEvent.click(screen.getByRole("button", { name: "Bound action" }));
  flush();
  expect(Number(screen.getByLabelText("Actions taken").textContent)).toBe(2);
});

it.each(["hover", "focus"])("u477_disabled_icon_button_shows_its_name_%s", async input => {
  render(u474Fixture);
  const button = screen.getByRole("button", { name: "Unavailable action" });

  if (input === "hover") fireEvent.pointerEnter(button, { pointerType: "mouse" });
  else { fireEvent.keyDown(document, { key: "Tab" }); button.focus(); }

  const tip = await screen.findByRole("tooltip");

  expect(tip.textContent).toBe(button.getAttribute("aria-label"));
  expect(button.getAttribute("aria-describedby")).toBe(tip.id);

  if (input === "focus") expect(document.activeElement).toBe(button);
});

it("u477_disabled_icon_button_does_not_act", () => {
  render(u474Fixture);
  const button = screen.getByRole("button", { name: "Unavailable action" });

  for (const detail of [0, 1]) fireEvent.click(button, { detail });
  expect(Number(screen.getByLabelText("Actions taken").textContent)).toBe(0);
});
