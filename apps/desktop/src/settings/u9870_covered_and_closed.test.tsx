import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { RequestedApp as App } from "../testing/requestedApp";
import { seedApp } from "../testing/seeds";

afterEach(() => { cleanup(); localStorage.clear(); });

const open = async () => {
  render(() => <App app={seedApp("agents-10", Date.now()).app} initialShelfOpen={false} reducedMotion={() => true} clock={Date.now} />);
  await screen.findAllByRole("treeitem");
};

const settings = () => fireEvent.keyDown(window, { key: ",", code: "Comma", metaKey: true });

it("u9870g_a_closed_surface_keeps_no_interior_mounted", async () => {
  await open();
  expect(document.querySelector("[data-surface=settings]")).toBeNull();
  expect(document.querySelector(".settings-view")).toBeNull();
  expect(document.querySelector(".pad-centre")?.childElementCount ?? 0).toBe(0);
  expect(document.querySelector(".board-centre")?.childElementCount ?? 0).toBe(0);
  expect(document.querySelectorAll(".drawer > :not(.drawer-controls)")).toHaveLength(0);
  settings();
  await screen.findByRole("region", { name: "Settings" });
  settings();
  fireEvent.keyDown(screen.getByRole("region", { name: "Settings" }), { key: "Escape" });
  await waitFor(() => expect(document.querySelector(".settings-view")).toBeNull());
});

it("u9870h_a_covered_centre_view_renders_nothing", async () => {
  await open();
  fireEvent.keyDown(window, { key: "g", code: "KeyG", metaKey: true, shiftKey: true });
  await waitFor(() => expect(document.querySelector(".map-level, .map-crumbs")).not.toBeNull());
  settings();
  await screen.findByRole("region", { name: "Settings" });
  expect(document.querySelector(".map-level, .map-crumbs")).toBeNull();
  expect(document.querySelector(".pane-screen")).not.toBeNull();
});
