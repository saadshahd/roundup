import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { OpenKnock } from "@contracts/share/OpenKnock";
import { copy } from "./copy";
import { KnockWait } from "./KnockWait";

afterEach(cleanup);

const knock = (patch: Partial<OpenKnock>): OpenKnock => ({ link: "rup://x", key: null, words: null, state: "proving", cause: null, ...patch });

const show = (patch: Partial<OpenKnock>, onCancel = vi.fn(async () => {})) => {
  render(() => <KnockWait knock={knock(patch)} workstream="Audit" owner="saadshahd" onCancel={onCancel} />);

  return onCancel;
};

it("sh24_the_knock_wait_shows_the_key_the_words_and_cancel", async () => {
  const cancel = show({ state: "waiting", key: "SHA256:3fQ", words: ["maple", "orbit", "canvas", "thunder"] });
  expect(screen.getByText(copy.signedWith("SHA256:3fQ"))).toBeTruthy();
  expect(screen.getAllByRole("listitem").map((item) => item.textContent)).toEqual(["maple", "orbit", "canvas", "thunder"]);
  fireEvent.click(screen.getByRole("button", { name: copy.cancel }));
  await waitFor(() => expect(cancel).toHaveBeenCalledTimes(1));
  cleanup();

  show({});
  expect(screen.getByText(copy.signing)).toBeTruthy();
  expect(screen.queryByRole("list")).toBeNull();
  expect(screen.getByRole("button", { name: copy.cancel })).toBeTruthy();
  cleanup();

  const cause = "denied";
  show({ state: "denied", cause });
  expect(screen.getByRole("status")).toBe(screen.getByText(cause));
  expect(screen.queryByRole("button", { name: copy.cancel })).toBeNull();
  cleanup();

  show({ state: "accepted", key: "SHA256:3fQ", words: ["a", "b", "c", "d"] });
  expect(screen.queryByRole("list")).toBeNull();
  expect(screen.queryByRole("button", { name: copy.cancel })).toBeNull();
});
