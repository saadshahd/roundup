import type { RailNode } from "@contracts/agent/RailNode";
import type { MenuEntry } from "../../ui/contextMenu";
import { dirOf } from "../../state/panels";
import { requestExtensionSettings } from "../../state/settingsRequest";
import { copy } from "../copy";

export type Candidate = MenuEntry & { when?: boolean };

export const offered = (candidates: readonly Candidate[]): MenuEntry[] =>
  candidates.flatMap(({ when, ...entry }) => (when === false ? [] : [entry]));

export const extensionEntry = (node: RailNode): MenuEntry => ({ id: "extension-settings", label: copy.extensionSettings, run: () => requestExtensionSettings(dirOf(node.id)) });
