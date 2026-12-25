import { cleanup, fireEvent, render, screen } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createSignal } from "solid-js";

const engine = { animateLayout: vi.fn<FoldEngine["animateLayout"]>(), animate: vi.fn<FoldEngine["animate"]>() };

import { Disclosure } from "./Disclosure";
import { AppTree } from "./TreeView";
import { TreeGroup, TreeItem, TreeItemLabel } from "@ui-sdk/solid/tree";
import { foldMotion } from "./fold";
import type { FoldEngine } from "./fold";

let stop = () => {};

const install = (reduced = false) => { stop = foldMotion(document, () => reduced, engine); };

beforeEach(() => {
  engine.animateLayout.mockReset().mockImplementation((_scope, update) => update().then(() => ({ finished: new Promise<void>(() => {}) })));
  engine.animate.mockReset();
});

afterEach(() => { stop(); cleanup(); });

const surfaces = () => (
  <>
    <Disclosure label="More"><p>more row</p></Disclosure>
    <AppTree aria-label="Tree" mode="none" items={[{ value: "a", label: "Group", children: [{ value: "b", label: "leaf" }] }]}>
      <TreeItem value="a"><TreeItemLabel>Group</TreeItemLabel><TreeGroup><TreeItem value="b"><TreeItemLabel>leaf</TreeItemLabel></TreeItem></TreeGroup></TreeItem>
    </AppTree>
    {(() => {
      const [open, setOpen] = createSignal(false);

      return <button type="button" class="rail-chevron" aria-expanded={open() ? "true" : "false"} onClick={() => setOpen(!open())}>Plain</button>;
    })()}
    <button type="button" aria-expanded="false">Tab</button>
  </>
);

it("u6398a_a_pointer_press_on_a_fold_starts_one_projection_through_the_fold_helper", async () => {
  install();
  render(surfaces);

  for (const [role, name] of [["button", "More"], ["treeitem", "Group"], ["button", "Plain"]] as const) {
    engine.animateLayout.mockClear();
    fireEvent.click(screen.getByRole(role, { name }), { detail: 1 });
    expect(engine.animateLayout, name).toHaveBeenCalledOnce();
  }
});

it("u6398a_a_press_on_a_non_fold_control_starts_no_projection", async () => {
  install();
  render(surfaces);
  fireEvent.click(screen.getByRole("button", { name: "Tab" }), { detail: 1 });
  await new Promise(resolve => setTimeout(resolve, 80));
  expect(engine.animateLayout).not.toHaveBeenCalled();
});

it("u6398b_a_second_press_retargets_the_running_projection", async () => {
  install();
  engine.animateLayout.mockImplementation(() => new Promise<{ finished: Promise<void> }>(() => {}));
  render(surfaces);
  const plain = screen.getByRole("button", { name: "Plain" });
  fireEvent.click(plain, { detail: 1 });
  const scope = engine.animateLayout.mock.calls[0]?.[0];
  fireEvent.click(plain, { detail: 1 });
  expect(engine.animateLayout).toHaveBeenCalledTimes(2);
  expect(engine.animateLayout.mock.calls[1]?.[0]).toBe(scope);
  expect(scope?.hasAttribute("data-fold-motion")).toBe(true);
  expect(document.querySelectorAll("[data-layout]").length).toBeGreaterThan(0);
  expect(engine.animate).not.toHaveBeenCalled();
});

it("u6398a_a_press_that_changes_nothing_leaves_no_projection_behind", async () => {
  install();
  render(() => <button type="button" class="rail-chevron" aria-expanded="false">Inert</button>);
  fireEvent.click(screen.getByRole("button", { name: "Inert" }), { detail: 1 });
  await new Promise(resolve => setTimeout(resolve, 120));
  expect(document.querySelectorAll("[data-layout], [data-fold-motion]")).toHaveLength(0);
  expect(engine.animate).not.toHaveBeenCalled();
});

it("u6398a_a_tree_branch_fades_its_leaving_rows_out_through_opacity", async () => {
  install();
  render(surfaces);
  const group = screen.getByRole("treeitem", { name: "Group" });
  fireEvent.click(group, { detail: 1 });
  await new Promise(resolve => setTimeout(resolve, 80));
  engine.animate.mockClear();
  fireEvent.click(group, { detail: 1 });
  await new Promise(resolve => setTimeout(resolve, 80));
  await vi.waitFor(() => expect(engine.animate).toHaveBeenCalledWith(expect.any(Element), { opacity: [1, 0] }, expect.anything()));
});

it("u6398c_a_keyboard_fold_starts_no_projection_and_reduced_motion_fades_only", async () => {
  install();
  render(surfaces);
  fireEvent.click(screen.getByRole("button", { name: "Plain" }), { detail: 0 });
  expect(engine.animateLayout).not.toHaveBeenCalled();
  expect(engine.animate).not.toHaveBeenCalled();
  stop(); install(true);
  fireEvent.click(screen.getByRole("button", { name: "More" }), { detail: 1 });
  await new Promise(resolve => setTimeout(resolve, 80));
  expect(engine.animateLayout).not.toHaveBeenCalled();

  for (const [, keyframes] of engine.animate.mock.calls) expect(Object.keys(keyframes)).toEqual(["opacity"]);
  expect(engine.animate).toHaveBeenCalled();
});

const twoGroups = () => {
  const [open, setOpen] = createSignal(true);

  return <section>
    <button type="button" class="rail-chevron" onClick={() => setOpen(!open())}>First</button>
    <div class="shelf-group-body" data-testid="first" hidden={!open()} data-open={open() ? "" : undefined} data-closed={open() ? undefined : ""}>first row</div>
    <div data-testid="below"><span>Second</span></div>
    <div class="shelf-group-body" data-testid="closed" hidden data-closed="">closed row</div>
    <div class="shelf-group-body" data-testid="open" data-open="">open row</div>
  </section>;
};

const fadesOf = (id: string) => engine.animate.mock.calls.filter(([element]) => element === screen.getByTestId(id)).map(([, keyframes]) => keyframes.opacity);

const press = async () => {
  fireEvent.click(screen.getByRole("button", { name: "First" }), { detail: 1 });
  await new Promise(resolve => setTimeout(resolve, 80));
};

it("u6398a_only_the_pressed_group_fades_and_every_block_below_it_slides", async () => {
  install();
  render(twoGroups);
  await press();
  expect(fadesOf("first")).toEqual([[1, 0]]);
  expect(screen.getByTestId("closed").hidden).toBe(true);
  expect(screen.getByTestId("below").getAttribute("data-layout")).toBe("position");
  await press();
  expect(fadesOf("first").at(-1)?.at(-1)).toBe(1);
  expect(fadesOf("closed")).toEqual([]);
  expect(fadesOf("open")).toEqual([]);
});

it("u6398c_reduced_motion_fades_only_the_group_that_opens", async () => {
  install(true);
  render(twoGroups);
  await press();
  expect(engine.animate).not.toHaveBeenCalled();
  await press();
  expect(fadesOf("first")).toEqual([[0, 1]]);
  expect(fadesOf("open")).toEqual([]);
});
