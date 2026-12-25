import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import { useBrowserStorage } from "../state/storage";
import { ShelfToggle } from "./ShelfToggle";

beforeEach(() => { window.localStorage.clear(); useBrowserStorage(window.localStorage); });

afterEach(cleanup);

const opens = async (name: string) => {
  const button = screen.getByRole("button", { name });
  let opened = 0;

  for (let i = 0; i < 2; i++) {
    fireEvent.pointerEnter(button, { pointerType: "mouse" });
    await new Promise(done => setTimeout(done, 300));

    if (screen.queryByRole("tooltip")) opened++;
    fireEvent.pointerLeave(button, { pointerType: "mouse", clientX: 900, clientY: 900 });
    await waitFor(() => expect(screen.queryByRole("tooltip")).toBeNull());
  }

  return opened;
};

it("u7489a_the_bench_button_tooltip_follows_show_once", async () => {
  window.localStorage.setItem("roundup:app-settings", JSON.stringify({ iconNames: "once" }));
  useBrowserStorage(window.localStorage);
  render(() => <ShelfToggle frame={{ open: () => false }} onToggle={() => {}} />);
  expect(await opens("Open the Bench")).toBe(1);
  cleanup();
  render(() => <ShelfToggle frame={{ open: () => false }} onToggle={() => {}} needs={2} />);
  expect(await opens("Open the Bench: 2 Pads need you")).toBe(2);
});
