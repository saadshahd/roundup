import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { copy } from "./copy";
import { AGENT, openShelf, openWalk, padOf } from "./padsFixture";

afterEach(cleanup);

const header = (): HTMLElement => {
  const found = document.querySelector<HTMLElement>(".pad-head");

  if (found === null) throw new Error("no header");

  return found;
};

const named = (name: string) => within(header()).queryByRole("button", { name });

const button = (name: string): HTMLElement => {
  const found = named(name);

  if (found === null) throw new Error(`no ${name} button`);

  return found;
};

describe("pv the Pad view's header", () => {
  it("pv1_the_pad_header_holds_icon_buttons_only", async () => {
    await openShelf([padOf("notes", AGENT, "word")]);
    await openWalk("notes");

    for (const name of [copy.exportMd, copy.delete, copy.edit]) expect(named(name)).not.toBeNull();

    for (const each of header().querySelectorAll("button:not(.pad-spine):not(.pad-keep-chip)")) expect(each.textContent).toBe("");
    expect(named(copy.done)).toBeNull();

    fireEvent.click(button(copy.edit));
    await waitFor(() => expect(named(copy.done)).not.toBeNull());
    expect(named(copy.edit)).toBeNull();
    expect(button(copy.done).textContent).toBe("");
  });

  it("pv1_the_pad_header_holds_icon_buttons_only: E opens Edit", async () => {
    await openShelf([padOf("notes", AGENT, "word")]);
    const walk = await openWalk("notes");

    fireEvent.keyDown(walk, { key: "e" });
    await waitFor(() => expect(named(copy.done)).not.toBeNull());
    expect(named(copy.edit)).toBeNull();
  });

  it("pv3_the_fold_body_renders_markdown_in_the_walk", async () => {
    const text = "# One\n\nbody\n\n<details>\n<summary>For Agents</summary>\n\nSee `crates/pressure` now\n\n</details>\n";
    const shelf = await openShelf([padOf("notes", AGENT, text)]);
    await openWalk("notes");

    const body = await waitFor(() => document.querySelector<HTMLElement>("details[data-pad-agents] .pad-agents-body") ?? Promise.reject(new Error("no fold")));
    const details = body.closest("details");

    if (details === null) throw new Error("no details");
    details.open = true;
    expect(body.querySelector("code")).not.toBeNull();
    expect(shelf.app.calls.filter(call => call.method === "pad.write")).toHaveLength(0);
  });
});
