import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { flush } from "solid-js";
import { describe, expect, it } from "vitest";
import { createFailures } from "./failures";
import { coreFailureCodes, coreFailureLabel, coreFailureText } from "../coreFailure";
import { createItemFailure } from "../state/itemFailure";
import { railCommand } from "../rail/railCommands";
import { RpcError } from "../app/seam";

const avoidWords = (): string[] => {
  const lines = readFileSync(resolve(process.cwd(), "../../GLOSSARY.md"), "utf8").split("\n");
  const words: string[] = [];
  let inTable = false;

  for (const line of lines) {
    if (/^\| *Code term *\| *User label *\| *Avoid *\|/.test(line)) { inTable = true; continue; }

    if (!line.startsWith("|")) { inTable = false; continue; }

    const cell = line.split("|")[3]?.split(/[.;]/)[0] ?? "";

    if (inTable) for (const word of cell.split(",")) if (word.trim() && word.trim() !== "—") words.push(word.trim().toLowerCase());
  }

  return words;
};

describe("MC56", () => {
  it("mc56_each_core_failure_has_an_app_label", () => {
    const avoid = avoidWords();
    expect(avoid.length).toBeGreaterThan(0);

    for (const text of [...coreFailureCodes.map(coreFailureLabel), coreFailureLabel("anything_else")]) {
      const lower = text.toLowerCase();
      expect(lower).not.toContain("herdr");
      expect(lower).not.toMatch(/core_|-32000|generation/);

      for (const word of avoid) expect(lower, word).not.toMatch(new RegExp(`\\b${word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\b`));
    }
  });

  it("mc56_a_coded_core_failure_shows_its_label", async () => {
    const failures = createFailures();

    await failures.attempt("t", Promise.reject(new Error("m1: core_closed: connection to herdr-core closed")), true);
    expect(failures.shown("t")?.entry.message).toBe(coreFailureLabel("core_closed"));
    failures.set("t", "live", "disk full", { started: true });
    flush();
    expect(failures.shown("t")?.entry.message).toBe("disk full");
    expect(coreFailureText("core_io: io: broken pipe")).toBe(coreFailureLabel("core_io"));
    expect(coreFailureText("unsupported_generation: herdr-core refused")).toBe(coreFailureLabel("unsupported_generation"));
  });
});

describe("CR8718", () => {
  it("cr8718c_a_registry_failure_maps_to_one_labelled_action", () => {
    const text = coreFailureText("registry_unsaved: core: cannot save terminals: registry writer stopped (herdr)");

    expect(text).toBe(coreFailureLabel("registry_unsaved"));
    expect(text.toLowerCase()).not.toMatch(/herdr|registry|writer/);
  });
});

describe("CR8718c railCommand", () => {
  it("cr8718c_the_daemons_internal_registry_refusal_reaches_the_restart_core_line", async () => {
    const commandFailure = createItemFailure(() => true);
    const rail = { refresh: async () => {}, commandFailure };

    await railCommand(rail, { call: () => Promise.reject(new RpcError(-32603, "registry_unsaved: core: cannot save terminals")), label: "New Agent" });

    expect(commandFailure.message()).toBe(`New Agent: ${coreFailureLabel("registry_unsaved")}`);
    expect(commandFailure.restartsCore()).toBe(true);
    expect(commandFailure.notice()).toBe(false);
  });
});
