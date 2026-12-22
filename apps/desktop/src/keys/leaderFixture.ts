import { fireEvent } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { armLeader, leaderArmed } from "./registry";

/** A fixture that mounts no `Leader` has nothing bound to `⌘K`, so the wait is armed directly. */
export const leaderKey = (code: string, init: KeyboardEventInit = {}, target: Document | Element = document): boolean => {
  const arm = new KeyboardEvent("keydown", { code: "KeyK", key: "k", metaKey: true, bubbles: true, cancelable: true });

  document.body.dispatchEvent(arm);

  if (!leaderArmed()) { armLeader(arm); flush(); }

  return fireEvent.keyDown(target, { code, key: code.replace(/^Key/, "").toLowerCase(), ...init });
};
