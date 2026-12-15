import { createRoot } from "solid-js";
import { expect, it, vi } from "vitest";
import { CHORDS, LEADER } from "./chords";
import { liveOwnerConflicts, registerKeys } from "./registry";

const hold = () => ({ available: () => true, invoke: () => {} });

it("pm2j_the_registry_throws_on_a_second_live_owner_of_an_app_or_leader_action", () => {
  const checks: (() => void)[] = [];
  const queued = vi.spyOn(globalThis, "queueMicrotask").mockImplementation((check) => void checks.push(check));

  for (const [scope, action] of [["app", CHORDS["map.open"]], ["leader", LEADER["leader.resume"]]] as const) {
    createRoot(dispose => {
      registerKeys({ kind: scope }, [{ action, capture: hold }]);
      registerKeys({ kind: scope }, [{ action, capture: hold }]);
      expect(liveOwnerConflicts()).toHaveLength(1);
      expect(checks.splice(0).map(check => () => check())).toSatisfy((all: (() => void)[]) => all.some(run => { try { run();

 return false; } catch (error) { return /second live owner/.test(String(error)); } }));
      dispose();
    });

    expect(liveOwnerConflicts()).toEqual([]);
  }

  queued.mockRestore();
});
