import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent } from "../testing/nodes";
import { mountRail, railCallsTo, rowOf } from "./railFixture";

type App = Awaited<ReturnType<typeof mountRail>>["app"];

afterEach(cleanup);

const untilOf = (app: App, index: number): number => {
  // SAFETY: the only caller of `agent.snooze` is the picker, which sends `{ id, until }`.
  const sent = railCallsTo(app, "agent.snooze")[index] as { id: string; until: number };

  return sent.until;
};

const opened = async (app: App, name: string, label: string) => {
  fireEvent.contextMenu(rowOf(name), { clientX: 120, clientY: 80 });
  await app.pickMenu(label);
};

it("nsz1_the_picker_offers_three_presets_and_a_typed_time", async () => {
  const { app } = await mountRail([agent("a", "needs-you", "asks", { name: "alpha" })]);

  app.handlers["agent.snooze"] = () => agent("a", "needs-you", "asks", { name: "alpha" });
  const before = Date.now();

  await opened(app, "alpha", "Snooze");

  const dialog = await screen.findByRole("dialog", { name: "Snooze" });
  const buttons = within(dialog).getAllByRole("button");

  expect(buttons).toHaveLength(4);
  fireEvent.click(buttons[0] ?? dialog);
  await waitFor(() => expect(railCallsTo(app, "agent.snooze")).toHaveLength(1));
  expect(railCallsTo(app, "agent.snooze")[0]).toMatchObject({ id: "a" });
  expect(untilOf(app, 0)).toBeGreaterThanOrEqual(before + 3 * 3_600_000);
  expect(untilOf(app, 0)).toBeLessThan(Date.now() + 3 * 3_600_000 + 1000);

  await opened(app, "alpha", "Snooze");

  const field = await screen.findByLabelText<HTMLInputElement>("Until");
  const later = new Date(Date.now() + 5 * 3_600_000);
  const local = new Date(later.getTime() - later.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);

  fireEvent.input(field, { target: { value: local } });
  fireEvent.click(screen.getByRole("button", { name: "Snooze" }));
  await waitFor(() => expect(railCallsTo(app, "agent.snooze")).toHaveLength(2));
  expect(untilOf(app, 1)).toBe(new Date(local).getTime());
});

it("nsz1_a_time_in_the_past_cannot_be_chosen", async () => {
  const { app } = await mountRail([agent("a", "needs-you", "asks", { name: "alpha" })]);

  await opened(app, "alpha", "Snooze");

  const field = await screen.findByLabelText<HTMLInputElement>("Until");

  fireEvent.input(field, { target: { value: "2001-01-01T09:00" } });
  expect(screen.getByRole("button", { name: "Snooze" })).toHaveProperty("disabled", true);
  expect(railCallsTo(app, "agent.snooze")).toHaveLength(0);
});

it("nsz1_only_a_needs_you_ask_offers_snooze", async () => {
  const { app } = await mountRail([agent("a", "working", "busy", { name: "alpha" }), agent("b", "error", "boom", { name: "beta" })]);

  for (const name of ["alpha", "beta"]) {
    fireEvent.contextMenu(rowOf(name), { clientX: 120, clientY: 80 });
    expect(app.shownMenus.at(-1)?.items.map(item => item.label)).not.toContain("Snooze");
  }
});

it("nsz4_a_snoozed_row_stays_in_the_rail_with_its_time", async () => {
  const until = Date.now() + 3_600_000;
  const { app } = await mountRail([agent("a", "needs-you", "asks", { name: "alpha", snoozed_until: until }), agent("b", "needs-you", "asks", { name: "beta" })]);

  expect(rowOf("alpha").querySelector(".snoozed-until")).not.toBeNull();
  expect(rowOf("beta").querySelector(".snoozed-until")).toBeNull();
  expect(rowOf("alpha").querySelector(".glyph")?.getAttribute("aria-label")).toBe(rowOf("beta").querySelector(".glyph")?.getAttribute("aria-label"));

  app.handlers["agent.unsnooze"] = () => agent("a", "needs-you", "asks", { name: "alpha" });
  fireEvent.contextMenu(rowOf("alpha"), { clientX: 120, clientY: 80 });
  expect(app.shownMenus.at(-1)?.items.map(item => item.label)).toContain("Unsnooze");
  expect(app.shownMenus.at(-1)?.items.map(item => item.label)).not.toContain("Snooze");
  await app.pickMenu("Unsnooze");
  await waitFor(() => expect(railCallsTo(app, "agent.unsnooze")).toEqual([{ id: "a" }]));
});
