import { describe, expect, it } from "vitest";
import { door } from "../testing/nodes";
import { doorStateLine, doorStateOf, doorStateText } from "./doorState";

const signal = { kind: "signal" } as const;

const stoppedBy = (label: string, extra = {}) => {
  const state = doorStateOf(door("r", "error", label, extra), signal, false, false);

  if (state === null) throw new Error("no state");

  return state;
};

describe("SAC the stopped Door", () => {
  it("sac3_the_stopped_door_names_the_cause_in_plain_words", () => {
    const lines: [string, string][] = [
      ["exited by signal: stopped by you", "r stopped. You stopped it."],
      ["exited by signal: ended by the memory guard", "r stopped. The memory guard ended it: this Mac was low on memory."],
      ["exited by signal: ended by an App quit", "r stopped. The App quit and ended it."],
      ["exited by signal: ended by a Daemon restart", "r stopped. The Daemon restarted and ended it."],
      ["exited by signal: not sent by roundup", "r stopped. It crashed."],
    ];

    const shown = lines.map(([label]) => doorStateText(stoppedBy(label), "r"));

    expect(shown).toEqual(lines.map(([, line]) => line));

    const crashed = doorStateOf(door("r", "error", "exited 2"), { kind: "code", code: 2 }, false, false);

    expect(crashed && doorStateText(crashed, "r")).toBe("r stopped. It crashed.");
    expect(shown.join()).not.toContain("exited by signal");
  });

  it("sac4_the_stopped_door_says_what_start_does", () => {
    expect(doorStateLine(stoppedBy("exited by signal: ended by an App quit", { has_conversation: true }), "")).toBe("Start picks up the same conversation.");
    expect(doorStateLine(stoppedBy("exited by signal: ended by an App quit"), "")).toBe("Start begins a new conversation.");
  });
});
