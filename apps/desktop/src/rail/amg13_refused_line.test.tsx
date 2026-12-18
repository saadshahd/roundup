import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Program } from "@contracts/guard/Program";
import { agent } from "../testing/nodes";
import { mountRail } from "./railFixture";

afterEach(cleanup);

const actor = { kind: "user", id: "user", parent: null } as const;

const vite: Program = { name: "vite", port: 443, user: "root", agent: "a", pids: [4123, 4124] };

const mountRefusing = async (programs: Program[]) => {
  let refused = programs;

  const mounted = await mountRail([agent("a", "working", "go", { name: "alpha" })], [], () => null, () => false, {}, [], { name: "p", path: "/p" }, app => {
    app.handlers["guard.refused"] = () => refused;
  });

  return { ...mounted, change: (next: Program[]) => {
    refused = next;
    mounted.app.emit({ name: "guard.refused", actor });
  } };
};

it("amg13_a_stop_that_failed_is_the_only_line", async () => {
  const { app, change } = await mountRefusing([]);

  await waitFor(() => expect(screen.queryByText(/would not stop/)).toBeNull());
  change([vite]);
  expect((await screen.findByText("1 program would not stop")).isConnected).toBe(true);
  expect(screen.getByText("vite :443 · runs as root · from alpha").isConnected).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Copy sudo kill" }));
  await waitFor(() => expect(app.clipboardWrites).toEqual(["sudo kill -9 4123 4124"]));
  change([{ ...vite, agent: "gone" }]);
  expect((await screen.findByText("vite :443 · runs as root · from Removed Agent")).isConnected).toBe(true);
  change([]);
  await waitFor(() => expect(screen.queryByText(/would not stop/)).toBeNull());
});
