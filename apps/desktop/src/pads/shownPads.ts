import type { Accessor } from "solid-js";
import type { PadRow } from "@contracts/pad/PadRow";
import type { PadList } from "./padList";
import type { ConnectedProject } from "../state/connectedProject";

/** U2744a: the per-Project reader is the membership boundary, independent of Rail selection. */
export const shownPads = (_connected: ConnectedProject, list: PadList): Accessor<readonly PadRow[]> => list.pads;
