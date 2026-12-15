import { createRoot } from "solid-js";
import { expect, it } from "vitest";
import { CHORDS, LEADER } from "./chords";
import { liveOwnerConflicts, registerKeys } from "./registry";

const hold = () => ({ available: () => true, invoke: () => {} });

it("pm2j_the_registry_throws_on_a_second_live_owner_of_an_app_or_leader_action", () => {
  for (const [scope, action] of [["app", CHORDS["map.open"]], ["leader", LEADER["leader.resume"]]] as const) {
    createRoot(dispose => {
      registerKeys({ kind: scope }, [{ action, capture: hold }]);
      expect(liveOwnerConflicts()).toEqual([]);
      registerKeys({ kind: scope }, [{ action, capture: hold }]);
      expect(liveOwnerConflicts()).toHaveLength(1);
      dispose();
    });

    expect(liveOwnerConflicts()).toEqual([]);
  }
});
