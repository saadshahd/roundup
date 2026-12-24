import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent } from "../testing/nodes";
import { mountRail, railCallsTo, rowOf } from "./railFixture";

afterEach(cleanup);

const actor = { kind: "user", id: "user", parent: null } as const;

const look = { phone: 7, name: "Ana's iPhone", agent: "a" };

const mountLooking = async () => {
  let looking = [look];
  let hidden: string[] = [];

  const mounted = await mountRail([agent("a", "working", "go", { name: "alpha" })], [], () => null, () => false, {}, [], { name: "p", path: "/p" }, app => {
    app.handlers["phone.looking"] = () => looking;
    app.handlers["phone.hidden"] = () => hidden;
    app.handlers["phone.disconnect"] = () => null;
    app.handlers["phone.setHidden"] = () => null;
  });

  return { ...mounted, change: (next: { looking?: typeof looking; hidden?: string[] }) => {
    looking = next.looking ?? looking;
    hidden = next.hidden ?? hidden;
    mounted.app.emit({ name: "phone.changed", actor });
  } };
};

const mark = async () => within(rowOf("alpha")).findByRole("button", { name: "Open on Ana's iPhone" });

it("ph8_the_row_shows_the_mark_and_tooltip_while_a_phone_looks", async () => {
  await mountLooking();
  const button = await mark();

  fireEvent.pointerEnter(button, { pointerType: "mouse" });
  expect((await within(document.body).findByRole("tooltip")).textContent).toContain(look.name);
});

it("ph8_disconnect_phone_closes_the_view_within_a_second", async () => {
  const { app } = await mountLooking();

  fireEvent.click(await mark());
  await app.pickMenu("Disconnect phone");
  await waitFor(() => expect(railCallsTo(app, "phone.disconnect")).toEqual([{ id: 7 }]));

  fireEvent.contextMenu(rowOf("alpha"), { clientX: 1, clientY: 1 });
  await app.pickMenu("Disconnect phone");
  await waitFor(() => expect(railCallsTo(app, "phone.disconnect")).toEqual([{ id: 7 }, { id: 7 }]));
});

it("ph8_the_mark_goes_when_the_phone_leaves", async () => {
  const { change } = await mountLooking();

  await mark();
  change({ looking: [] });
  await waitFor(() => expect(within(rowOf("alpha")).queryByRole("button", { name: /^Open on/ })).toBeNull());
});

it("ph9_the_menu_item_is_checked_and_the_row_shows_no_mark", async () => {
  const { app, change } = await mountLooking();

  await mark();
  fireEvent.contextMenu(rowOf("alpha"), { clientX: 1, clientY: 1 });
  expect(app.shownMenus.at(-1)?.items.flatMap(item => item.children ?? []).find(item => item.label === "Phone access")?.checked).toBe(true);
  await app.pickMenu("Phone access");
  await waitFor(() => expect(railCallsTo(app, "phone.setHidden")).toEqual([{ node: "a", on: true }]));

  change({ hidden: ["a"] });
  await waitFor(() => expect(within(rowOf("alpha")).queryByRole("button", { name: /^Open on/ })).toBeNull());
  fireEvent.contextMenu(rowOf("alpha"), { clientX: 1, clientY: 1 });
  expect(app.shownMenus.at(-1)?.items.flatMap(item => item.children ?? []).find(item => item.label === "Phone access")?.checked).toBe(false);
});
