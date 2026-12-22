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

export const restoreScrollback = async (
  connected: ConnectedProject, id: string, incarnation: string | undefined, emulator: Emulator,
  complete: boolean, after: number | undefined, current: () => boolean,
): Promise<number | null> => {
  if (!incarnation || !current() || !complete || after === undefined) return null;

  const replay = await catchUp(connected, id, incarnation, after);

  if (!current() || replay?.kind !== "contiguous") return null;

  emulator.write(fromBase64(replay.data));

  return replay.after;
};
