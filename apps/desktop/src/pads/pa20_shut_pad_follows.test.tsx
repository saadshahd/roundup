import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { AGENT, openShelf, padOf, padShown } from "./padsFixture";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const must = <Found,>(found: Found | null | undefined): Found => {
  if (found === null || found === undefined) throw new Error("missing element");

  return found;
};

const spine = () => document.querySelector<HTMLElement>(".pad-spine");

const shutPad = async () => {
  const shelf = await openShelf([{ ...padOf("plan", AGENT), need: { kind: "pick", why: "choose one", by: AGENT, at: 1 } }], false, false, "/p", { search: false });

  fireEvent.click(must(document.querySelector<HTMLElement>("[data-pad-need]")));
  await padShown();
  fireEvent.click(must(spine()));
  await waitFor(() => expect(document.querySelector('.pad-centre[data-open="true"]')).toBeNull());

  return shelf;
};

it("pa20_renaming_a_shut_pad_reopens_it_under_its_new_name", async () => {
  const { app, state } = await shutPad();

  state.pads = state.pads.map(pad => ({ ...pad, name: "plan2" }));
  app.emit({ actor: AGENT, name: "pad.renamed", data: { incarnation: "1", name: "plan2", previous_name: "plan" } });
  await screen.findByRole("button", { name: "plan2", expanded: false });

  fireEvent.click(must(spine()));
  await waitFor(() => expect(document.querySelector('.pad-centre[data-open="true"]')?.getAttribute("aria-label")).toBe("plan2"));
});

it("pa20_deleting_a_shut_pad_removes_its_spine", async () => {
  const { app, state } = await shutPad();

  state.pads = [];
  app.emit({ actor: AGENT, name: "pad.deleted", data: { name: "plan" } });
  await waitFor(() => expect(spine()).toBeNull());
});
