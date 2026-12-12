import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import type { ProjectMap } from "@contracts/project/ProjectMap";
import { mountNavigation } from "../testing/navigationFixture";
import { agent } from "../testing/nodes";
import { railCallsTo } from "../rail/railFixture";

const file = (path: string, lines = 100) => ({ path, lines });

const read = (files: string[], described: Record<string, string> = {}): ProjectMap => ({
  files: files.map(path => file(path)),
  directories: [{ path: "", description: null }, ...Object.entries(described).map(([path, description]) => ({ path, description }))],
});

const stage = (width: number, height: number) => {
  const own = (name: "clientWidth" | "clientHeight", value: number) => Object.defineProperty(HTMLElement.prototype, name, { configurable: true, get() { return this instanceof HTMLElement && this.classList.contains("map-stage") ? value : 0; } });

  own("clientWidth", width);
  own("clientHeight", height);
};

beforeEach(() => stage(1000, 600));

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); });

const opened = async (answer: () => ProjectMap) => {
  const view = await mountNavigation(false, 1, 3, true);

  view.daemon.handlers["project.map"] = answer;
  view.daemon.handlers["agent.spawn"] = () => agent("describer", "working", "working");
  view.connected().rail.select(null);
  fireEvent.click(within(screen.getByRole("group", { name: "Nothing selected" })).getByRole("button", { name: "Map" }));
  await screen.findByRole("region", { name: "Map" });
  await waitFor(() => expect(document.querySelectorAll(".map-level:not([inert]) .map-tile").length).toBeGreaterThan(0));

  return view;
};

const open = (name: string) => {
  const found = [...document.querySelectorAll<HTMLButtonElement>(".map-level:not([inert]) .map-tile")].find(tile => tile.querySelector(".map-tile-name")?.textContent === name);

  if (!found) throw new Error(`no tile ${name}`);
  fireEvent.click(found, { detail: 0 });
};

const count = () => {
  const found = screen.queryByRole("button", { name: /^Describe \d+ folders?$/ })?.textContent?.match(/\d+/)?.[0];

  return found === undefined ? 0 : Number(found);
};

const closeMap = () => fireEvent.click(within(screen.getByRole("region", { name: "Map" })).getByRole("button", { name: "Close" }));

it("pm4a_the_describe_button_counts_the_bare_folders_in_view", async () => {
  const files = ["crates/rup/a.rs", "crates/contracts/a.rs", "crates/pads/a.rs", "apps/desktop/a.ts", "docs/a.md", "docs/b.md", "big/one.rs", ...Array.from({ length: 6 }, (_, n) => `tiny${n}/a.rs`)];
  const view = await opened(() => ({ ...read(files, { "apps/desktop": "The App", docs: "Docs" }), files: files.map(path => file(path, path.startsWith("tiny") ? 1 : path === "big/one.rs" ? 5000 : 100)) }));

  // crates, big and the six tiny folders are bare; "apps/desktop" is described, docs is described; tiny ones sit in "+N smaller".
  expect(count()).toBe(2);

  open("crates");
  await waitFor(() => expect(count()).toBe(3));

  closeMap();
  cleanup();
  await opened(() => read(["only/a.rs", "kept/b.rs"], { kept: "Kept" }));
  expect(count()).toBe(1);
  expect(view.app.calls.filter(call => call.method === "agent.spawn")).toHaveLength(0);
});

it("pm4a_a_folded_tile_counts_once_and_files_and_kinds_count_none", async () => {
  await opened(() => read(["apps/desktop/a.ts", "docs/a.md"], { docs: "Docs" }));
  expect(count()).toBe(1);

  open("apps/desktop");
  await waitFor(() => expect(count()).toBe(0));

  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  fireEvent.click(screen.getByRole("radio", { name: "Kinds" }), { detail: 0 });
  await waitFor(() => expect(count()).toBe(0));
});

it("pm4a_cancel_closes_the_prompt_and_starts_nothing", async () => {
  const view = await opened(() => read(["crates/rup/a.rs", "crates/pads/a.rs", "docs/a.md"], { docs: "Docs" }));

  open("crates");
  await waitFor(() => expect(count()).toBe(2));
  fireEvent.click(screen.getByRole("button", { name: "Describe 2 folders" }));
  await screen.findByRole("dialog");
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(count()).toBe(2);
  expect(railCallsTo(view.app, "agent.spawn")).toHaveLength(0);
});

it("pm4b_start_agent_calls_spawn_once_with_the_project_folder_and_the_prompt", async () => {
  const view = await opened(() => read(["crates/rup/a.rs", "crates/contracts/a.rs", "crates/pads/a.rs", "docs/a.md"], { docs: "Docs" }));
  const project = view.connected().project;

  open("crates");
  await waitFor(() => expect(count()).toBe(3));
  fireEvent.click(screen.getByRole("button", { name: "Describe 3 folders" }));
  fireEvent.click(await screen.findByRole("button", { name: "Start Agent" }));

  await waitFor(() => expect(railCallsTo(view.app, "agent.spawn")).toHaveLength(1));
  // SAFETY: the fake records the params the map sent, which carry these four fields.
  const params = railCallsTo(view.app, "agent.spawn")[0] as { cwd: string; prompt: string; parent: null; name: string };

  expect(params).toMatchObject({ cwd: project.path, parent: null, name: "Describe folders" });
  expect(params.prompt).toMatch(new RegExp(`^Describe these 3 folders of ${project.name} in one line each, so the Project map shows what each one holds:\n\n- crates/(rup|contracts|pads)\n- crates/\\w+\n- crates/\\w+\n\nFor each folder`));
  expect([...params.prompt.matchAll(/^- (\S+)$/gm)].map(match => match[1]).sort()).toEqual(["crates/contracts", "crates/pads", "crates/rup"]);
  expect(params.prompt.endsWith("- Otherwise, create a README.md in the folder holding only the sentence.\n\nChange nothing else, then land your change.")).toBe(true);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(count()).toBe(3);
});

it("pm4b_a_single_folder_reads_this_1_folder", async () => {
  const view = await opened(() => read(["only/a.rs", "kept/b.rs"], { kept: "Kept" }));

  fireEvent.click(screen.getByRole("button", { name: "Describe 1 folder" }));
  fireEvent.click(await screen.findByRole("button", { name: "Start Agent" }));
  await waitFor(() => expect(railCallsTo(view.app, "agent.spawn")).toHaveLength(1));

  // SAFETY: the recorded params carry the prompt the map sent.
  expect((railCallsTo(view.app, "agent.spawn")[0] as { prompt: string }).prompt.startsWith(`Describe this 1 folder of ${view.connected().project.name} in one line each`)).toBe(true);
});

it("pm4b_the_next_opening_reads_the_new_descriptions", async () => {
  let answered = read(["crates/rup/a.rs", "docs/a.md"], { docs: "Docs" });
  const view = await opened(() => answered);

  expect(count()).toBe(1);
  answered = read(["crates/rup/a.rs", "docs/a.md"], { docs: "Docs", "crates/rup": "The rup" });
  view.connected().rail.select(null);
  closeMap();
  fireEvent.click(within(screen.getByRole("group", { name: "Nothing selected" })).getByRole("button", { name: "Map" }));
  await waitFor(() => expect(document.querySelector(".map-tile-description")?.textContent).toBeTruthy());

  expect(railCallsTo(view.app, "project.map")).toHaveLength(2);
  expect(count()).toBe(0);
});
