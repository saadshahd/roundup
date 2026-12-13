import { createContext, createSignal, Show, useContext } from "solid-js";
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
  /** Sends one edit to the owner's Mac; a failure keeps `text` under `key` for `SharedLines`, a success clears it. */
  edit: <T>(key: string, text: string, method: string, params: EditParams) => Promise<T>;
  kept: (key: string) => string | undefined;
  onCopyFailed: (error: Error) => void;
};

export const SharingContext = createContext<Sharing | null>(null);

export const useSharing = (): Sharing | null => useContext(SharingContext);

/** SH31: the writer of a Pad, Todo or Message in a shared Workstream, the viewer when no Actor is given; nothing outside one. */
export const WriterLine = (props: { actor?: Actor | undefined }): JSX.Element => {
  const sharing = useSharing();

  const actor = (): Actor => props.actor ?? { kind: "guest", id: sharing?.login ?? "", parent: null };

  return <Show when={sharing}>{shared => <span class="share-writer">{writerLine(actor(), { own: actor().kind !== "agent" && actor().id === shared().login })}</span>}</Show>;
};

/** SH31, SH32: the writer of a Pad or Todo and, beside it, the text of a failed edit of `key` with its cause. */
export const SharedLines = (props: { actor?: Actor | undefined; key: string }): JSX.Element => {
  const sharing = useSharing();

  return <Show when={sharing}>{shared => <>
    <WriterLine actor={props.actor} />
    <Show when={shared().kept(props.key)}>{text => <EditFailure app={shared().app} mac={shared().mac} text={text()} onCopyFailed={shared().onCopyFailed} />}</Show>
  </>}</Show>;
};

/** A write sent to the owner's Mac in a Guest window, to `direct` anywhere else. */
export const written = <T, P extends EditParams>(sharing: Sharing | null, key: string, text: string, method: string, params: P, direct: (params: P) => Promise<T>): Promise<T> => sharing ? sharing.edit<T>(key, text, method, params) : direct(params);

export function sharingOf(guest: Guest, app: Sharing["app"], connection: () => ConnectedProject | undefined, onCopyFailed: Sharing["onCopyFailed"]): Sharing;
export function sharingOf(guest: Guest | undefined, app: Sharing["app"], connection: () => ConnectedProject | undefined, onCopyFailed: Sharing["onCopyFailed"]): Sharing | null;
export function sharingOf(guest: Guest | undefined, app: Sharing["app"], connection: () => ConnectedProject | undefined, onCopyFailed: Sharing["onCopyFailed"]): Sharing | null {
  if (!guest) return null;

  const [kept, setKept] = createSignal<ReadonlyMap<string, string>>(new Map());

  const keep = (key: string, text: string | undefined) => setKept(was => new Map(was).set(key, text ?? ""));

  return {
    login: guest.login,
    mac: copy.ownersMac(guest.owner),
    app,
    onCopyFailed,
    kept: key => kept().get(key) || undefined,
    edit: async <T,>(key: string, text: string, method: string, params: EditParams) => {
      const open = connection();

      try {
        if (!open) throw new Error(copy.ownersMac(guest.owner));

        // SAFETY: the Daemon returns the edited method's own result, and the caller names that method's type.
        const result = (await open.app.rpc("share.edit", { link: guest.link, method, params })).result as T;

        keep(key, undefined);

        return result;
      } catch (thrown) {
        keep(key, text);

        throw thrown;
      }
    },
  };
}
