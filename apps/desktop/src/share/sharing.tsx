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

export type EditParams = Record<string, string | number | boolean | null>;

export type Sharing = {
  login: string;
  mac: string;
  app: Pick<App, "writeClipboardText">;
  edit: <T>(key: string, text: string, method: string, params: EditParams) => Promise<T>;
  kept: (key: string) => string | undefined;
  onCopyFailed: (error: Error) => void;
};

export const SharingContext = createContext<Sharing | null>(null);

export const useSharing = (): Sharing | null => useContext(SharingContext);

export const WriterLine = (props: { actor?: Actor | undefined }): JSX.Element => {
  const sharing = useSharing();

  const actor = (): Actor => props.actor ?? { kind: "guest", id: sharing?.login ?? "", parent: null };

  return <Show when={sharing}>{shared => <span class="share-writer">{writerLine(actor(), { own: actor().kind !== "agent" && actor().id === shared().login })}</span>}</Show>;
};

export const SharedFailure = (props: { key: string }): JSX.Element => {
  const sharing = useSharing();

  return <Show when={sharing}>{shared => <Show when={shared().kept(props.key)}>{text => <EditFailure app={shared().app} mac={shared().mac} text={text()} onCopyFailed={shared().onCopyFailed} />}</Show>}</Show>;
};

export const SharedLines = (props: { actor?: Actor | undefined; key: string }): JSX.Element => <>
  <WriterLine actor={props.actor} />
  <SharedFailure key={props.key} />
</>;

export const written = <T, P extends EditParams>(sharing: Sharing | null, key: string, text: string, method: string, direct: (params: P) => Promise<T>, params: P): Promise<T> => sharing ? sharing.edit<T>(key, text, method, params) : direct(params);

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

        // SAFETY: the caller names T as the result type of the method it passes.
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
