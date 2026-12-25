import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { AgentLoad } from "@contracts/project/AgentLoad";
import { agent } from "../testing/nodes";
import { mountRail, rowOf } from "./railFixture";

afterEach(cleanup);

const heavy: AgentLoad = { level: "heavy", cores: 3.4, top: [{ name: "oxlint", cores: 1.4 }, { name: "git", cores: 0.3 }], written_bytes_per_sec: 12_000_000, fseventsd: null };

const daemon = { kind: "user", id: "you", parent: null } as const;

it("crr5_re10700_a_heavy_agent_shows_a_mark_beside_its_age", async () => {
  const { app } = await mountRail([agent("a", "working", "lint", { name: "linter" }), agent("b", "idle", "ok", { name: "helper" })], []);
  const tip = "Loading the Mac: 3.4 cores. oxlint 1.4, git 0.3. Writing 12 MB/s.";

  app.emit({ name: "agent.resourcesChanged", data: { id: "a", load: heavy }, actor: daemon });
  await waitFor(() => expect(rowOf("linter").querySelector("[data-slot=load] [role=img]")?.getAttribute("aria-label")).toBe(tip));
  expect(rowOf("linter").querySelector("[data-slot=load] [role=img]")?.textContent).toBe("");
  expect(rowOf("linter").querySelector(".row-age")).not.toBeNull();
  expect(rowOf("helper").querySelector("[data-slot=load] [role=img]")).toBeNull();
  expect(rowOf("helper").querySelector(".row-age")).not.toBeNull();

  app.emit({ name: "agent.resourcesChanged", data: { id: "a", load: null }, actor: daemon });
  await waitFor(() => expect(rowOf("linter").querySelector("[data-slot=load] [role=img]")).toBeNull());
  expect(rowOf("linter").querySelector(".row-age")).not.toBeNull();
});

it("re10701_the_tip_names_fseventsd_and_its_dirs", async () => {
  const { app } = await mountRail([agent("a", "working", "lint", { name: "linter" })], []);
  const fseventsd = { memory_bytes: 81_200_000_000, cores: 1.4, dirs: ["target/", "node_modules/"] };
  const label = () => rowOf("linter").querySelector(".row-state [role=img]")?.getAttribute("aria-label");

  app.emit({ name: "agent.resourcesChanged", data: { id: "a", load: { ...heavy, level: "high", cores: 0.2, top: [], written_bytes_per_sec: 0, fseventsd } }, actor: daemon });
  await waitFor(() => expect(label()).toContain("Loading the Mac: 0.2 cores. fseventsd 81.2 GB, 1.4 cores · churn: target/, node_modules/."));

  app.emit({ name: "agent.resourcesChanged", data: { id: "a", load: { ...heavy, level: "high", cores: 0.2, top: [], written_bytes_per_sec: 0, fseventsd: { ...fseventsd, cores: 0.3 } } }, actor: daemon });
  await waitFor(() => expect(label()).toContain("Loading the Mac: 0.2 cores. fseventsd 81.2 GB · churn: target/, node_modules/."));
});
