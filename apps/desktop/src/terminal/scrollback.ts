import type { ConnectedProject } from "../state/connectedProject";
import type { Emulator } from "./emulator";
import { refusedForNoId } from "./callId";
import { fromBase64 } from "./base64";
import { removeStoredKeys } from "../state/storage";

export const removeLeftoverScrollback = (): Promise<string | null> => removeStoredKeys("roundup:terminal-scrollback");

const catchUp = async (connected: ConnectedProject, id: string, incarnation: string, after: number) => {
  if (refusedForNoId("terminal.catchUp", id)) return null;

  return connected.app.rpc("terminal.catchUp", { id, incarnation, after }).catch(thrown => {
    if (!(thrown instanceof Error)) throw thrown;

    return null;
  });
};

const MAX_CATCHUP_BYTES = 8192;

export const restoreScrollback = async (
  connected: ConnectedProject, id: string, incarnation: string | undefined, emulator: Emulator,
  complete: boolean, after: number | undefined, current: () => boolean,
): Promise<number | null> => {
  if (!incarnation || !current() || !complete || after === undefined) return null;

  const replay = await catchUp(connected, id, incarnation, after);

  if (!current() || replay?.kind !== "contiguous") return null;

  const bytes = fromBase64(replay.data);

  if (bytes.length > MAX_CATCHUP_BYTES && emulator.isAtBottom?.() && emulator.scrollPlace?.() === null) {
    return null;
  }

  if (bytes.length > 0) {
    if (emulator.parsesOffThread === true && emulator.write.length >= 2) {
      await new Promise<void>((resolve) => emulator.write(bytes, resolve));
    } else {
      emulator.write(bytes);
    }
  }

  return replay.after;
};
