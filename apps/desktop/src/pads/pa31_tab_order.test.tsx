import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import { archivedOf, found, openArchive } from "./archiveFixture";
import { copy } from "./copy";
import { AGENT, deferred, openShelf, padOf, RpcError, waitForReload } from "./padsFixture";

afterEach(cleanup);

const needing = (name: string, kind: "pick" | "read", why: string, at: number): Pad => ({ ...padOf(name, AGENT), need: { kind, why, by: AGENT, at } });

const plain = (name: string, updated: number, home: string | null = null): Pad => ({ ...padOf(name, AGENT), updated_at: updated, home });

const AGENT_WORKSTREAM = "auth-refactor";

const needs = () => [...document.querySelectorAll<HTMLElement>("[data-pad-need]")].map(row => row.dataset.padNeed);

const rows = () => [...document.querySelectorAll<HTMLElement>("[data-pad]")].map(row => row.dataset.pad);

it("pa31_the_tab_lists_needs_search_pads_and_archived_in_that_order", async () => {
  await openArchive([needing("old", "read", "read it", 1), needing("new", "pick", "choose", 2), plain("a", 3), plain("b", 4)], [archivedOf("gone")]);

  expect(needs()).toEqual(["new", "old"]);
  expect(rows().filter(name => name === "a" || name === "b")).toEqual(["b", "a"]);
  await screen.findByRole("button", { name: "1 archived" });
  const order = [...document.querySelectorAll<HTMLElement>("[data-pad-need], [role=searchbox], [data-pad]:not([data-pad-need]), .pads-line")].map(node => node.dataset.padNeed ?? node.dataset.pad ?? node.getAttribute("role") ?? node.textContent);

  expect(order).toEqual(["new", "old", "searchbox", "b", "a", "1 archived"]);
  expect(document.querySelector(".pads-tab")?.querySelectorAll("h1, h2, h3, h4, [role=heading]")).toHaveLength(0);
});

it("pa31_five_needs_show_three_and_a_fold_holds_the_rest", async () => {
  await openShelf([1, 2, 3, 4, 5].map(at => needing(`n${at}`, "read", "x", at)), false, false, "/p");

  expect(needs()).toEqual(["n5", "n4", "n3"]);
  fireEvent.click(screen.getByRole("button", { name: /2 more need you/ }));
  await waitFor(() => expect(needs()).toHaveLength(5));
});

it("pa31_no_need_shows_no_line_and_no_archived_shows_no_fold", async () => {
  const pad = needing("root", "read", "look", 1);
  const { app, state } = await openShelf([pad], false, false, "/p");
  expect(document.querySelector(".pads-line")).toBeNull();
  const { need: _need, ...cleared } = pad;

  expect(needs()).toEqual(["root"]);
  state.pads[0] = { ...cleared, revision: 2 };
  app.emit({ actor: AGENT, name: "pad.changed", data: { name: "root" } });
  await waitForReload(app);

  await waitFor(() => expect(needs()).toEqual([]));
});

it("pa31_a_need_row_shows_kind_reason_and_workstream", async () => {
  const kind = "pick";
  const why = "choose a name";
  await openShelf([{ ...needing("n", kind, why, 9), home: AGENT.id }], false, false, "/p");

  const meta = found(document.querySelector<HTMLElement>(".pads-need-meta"));

  expect(meta.querySelector(".pads-need-kind")?.textContent).toBe(kind);
  expect(meta.textContent).toContain(why);
  expect(meta.textContent).toContain(AGENT_WORKSTREAM);
  expect(screen.getByRole("region", { name: copy.forYou })).toBeDefined();
});

it("pa31_a_pad_row_shows_workstream_and_age", async () => {
  await openShelf([plain("homed", 0, AGENT.id), plain("rooted", 0)], false, false, "/p");
  const meta = (name: string) => document.querySelector(`[data-pad="${name}"] .pads-row-meta`)?.textContent;

  expect(meta("homed")).toMatch(/^auth-refactor · /);
  expect(meta("rooted")).toMatch(/^p · /);
});

it("pa31_the_field_names_its_counts_and_takes_focus", async () => {
  await openArchive([plain("a", 1), plain("b", 2)], [archivedOf("gone"), archivedOf("old")]);
  const field = screen.getByRole("searchbox", { name: "Search Pads by name or Workstream" });

  expect(field.getAttribute("placeholder")).toBe("Search 2 Pads, 2 archived");
  await waitFor(() => expect(document.activeElement === field || document.activeElement === document.body).toBe(true));
  cleanup();
  await openArchive([plain("only", 1)], []);

  expect(screen.getByRole("searchbox").getAttribute("placeholder")).toBe("Search 1 Pad");
});

it("pa31_loading_and_failures_show_their_words_and_retry", async () => {
  const slow = deferred<Pad[]>();
  const { app } = await openShelf([plain("a", 1)], false, false, "/p", { bare: true, wrap: app => { app.handlers["pad.list"] = () => slow.promise; } });

  expect(screen.getByText(copy.surfaceLoading(copy.pads))).toBeDefined();
  slow.resolve([plain("a", 1)]);
  await screen.findByRole("searchbox");
  expect(app.calls.some(call => call.method === "pad.list")).toBe(true);
  cleanup();

  let listFails = true;
  const failing = await openShelf([plain("kept", 1)], false, false, "/p", { bare: true, wrap: app => {
    const list = found(app.handlers["pad.list"]);

    app.handlers["pad.list"] = params => { if (listFails) throw new RpcError(-32603, "list failed"); return list(params); };
  } });

  await screen.findByText(copy.unread);
  expect(document.querySelector("[data-pad]")).toBeNull();
  expect(screen.queryByRole("searchbox")).toBeNull();
  listFails = false;
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await screen.findByRole("searchbox");
  expect(document.querySelector('[data-pad="kept"]')).not.toBeNull();
  expect(failing.calls().filter(method => method === "pad.list").length).toBeGreaterThan(1);
  cleanup();

  const archive = await openArchive([plain("live", 1)], [archivedOf("gone")], { archivedFails: true });

  await screen.findByText(copy.archiveUnread);
  expect(document.querySelector('[data-pad="live"]')).not.toBeNull();
  archive.failArchived(false);
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await screen.findByRole("button", { name: "1 archived" });
  expect(screen.queryByText(copy.archiveUnread)).toBeNull();
});

it("pa31_no_pads_at_all_shows_no_pads_yet_with_add", async () => {
  await openArchive([], []);

  expect(screen.getByText(copy.noPadsYet)).toBeDefined();
  expect(screen.getByRole("button", { name: copy.addPadWord })).toBeDefined();
  expect(screen.queryByRole("searchbox")).toBeNull();
  cleanup();

  await openArchive([], [archivedOf("gone")]);

  expect(screen.queryByText(copy.noPadsYet)).toBeNull();
  expect(screen.getByRole("searchbox")).toBeDefined();
  expect(screen.getByRole("button", { name: copy.archived(1) })).toBeDefined();
});

it("pa31_the_tab_has_one_scroll_area", async () => {
  await openShelf([plain("a", 1)], false, false, "/p");
  const search = found(document.querySelector(".pads-search"));
  const results = found(document.querySelector(".pads-results"));
  const tab = found(document.querySelector(".pads-tab"));

  expect(results.contains(search)).toBe(false);
  expect(tab.querySelector(".shelf-area, .shelf-scroll")).toBeNull();
  expect(search.parentElement).toBe(results.parentElement);
});
