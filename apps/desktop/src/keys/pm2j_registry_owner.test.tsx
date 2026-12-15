import { createRoot } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { CHORDS, LEADER } from "./chords";
import { liveOwnerConflicts, registerKeys } from "./registry";

const hold = () => ({ available: () => true, invoke: () => {} });

afterEach(() => vi.useRealTimers());

it("pm2j_the_registry_throws_on_a_second_live_owner_of_an_app_or_leader_action", () => {
  vi.useFakeTimers();

  for (const [scope, action] of [["app", CHORDS["map.open"]], ["leader", LEADER["leader.resume"]]] as const) {
    createRoot(dispose => {
      registerKeys({ kind: scope }, [{ action, capture: hold }]);
      registerKeys({ kind: scope }, [{ action, capture: hold }]);
      expect(liveOwnerConflicts()).toHaveLength(1);
      expect(() => vi.runAllTimers()).toThrow(/second live owner/);
      dispose();
    });

    expect(liveOwnerConflicts()).toEqual([]);
  }
});
