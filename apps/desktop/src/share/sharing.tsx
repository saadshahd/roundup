import { createContext, Show, useContext } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { App } from "../app/seam";
import "./share.css";
import type { ConnectedProject } from "../state/connectedProject";
import type { Guest } from "./GuestShare";
import { EditFailure } from "./EditFailure";
import { copy } from "./copy";
import { writerLine } from "./writer";
import type { Actor } from "@contracts/Actor";

/** The JSON fields of one edit call. */
export type EditParams = Record<string, string | number | boolean | null>;

/** SH31, SH32: present while the window is a Guest's; a window that is not shared has none. */
export type Sharing = {
  login: string;
  mac: string;
  app: Pick<App, "writeClipboardText">;
  edit: <T>(method: string, params: EditParams) => Promise<T>;
  onCopyFailed: (error: Error) => void;
};

export const SharingContext = createContext<Sharing | null>(null);

export const useSharing = (): Sharing | null => useContext(SharingContext);

/** SH31: the writer of a Pad, Todo or Message in a shared Workstream, the viewer when no Actor is given; nothing outside one. */
export const WriterLine = (props: { actor?: Actor }): JSX.Element => {
  const sharing = useSharing();

  const actor = (): Actor => props.actor ?? { kind: "guest", id: sharing?.login ?? "", parent: null };

  return <Show when={sharing}>{shared => <span class="share-writer">{writerLine(actor(), { own: actor().kind !== "agent" && actor().id === shared().login })}</span>}</Show>;
};

/** SH32: the cause of a failed Guest edit, beside the field that keeps `text`. */
export const SharedEditFailure = (props: { text: string }): JSX.Element => {
  const sharing = useSharing();

  return <Show when={sharing}>{shared => <EditFailure app={shared().app} mac={shared().mac} text={props.text} onCopyFailed={shared().onCopyFailed} />}</Show>;
};

export const sharingOf = (guest: Guest, app: Sharing["app"], connection: () => ConnectedProject | undefined, onCopyFailed: Sharing["onCopyFailed"]): Sharing => ({
  login: guest.login,
  mac: copy.ownersMac(guest.owner),
  app,
  onCopyFailed,
  edit: async <T,>(method: string, params: EditParams) => {
    const open = connection();

    if (!open) throw new Error(copy.ownersMac(guest.owner));

    // SAFETY: the Daemon returns the edited method's own result, and the caller names that method's type.
    return (await open.app.rpc("share.edit", { link: guest.link, method, params })).result as T;
  },
});
