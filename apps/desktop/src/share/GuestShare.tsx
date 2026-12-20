import { createEffect, createSignal, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { OpenKnock } from "@contracts/share/OpenKnock";
import type { ShareCopy } from "@contracts/share/ShareCopy";
import type { ProjectCalls } from "../app/seam";
import { plainFailure } from "../app/refusalCopy";
import { useConnectedProject } from "../state/connectedProject";
import { useDisplayNow } from "../state/clock";
import { copy } from "./copy";
import { KnockWait } from "./KnockWait";
import { followCopy } from "./copyFollow";
import { SharedEmpty, SharedRows } from "./SharedRows";

export type Guest = { link: string; login: string; owner: string; workstream: string };

export const GuestShare = (props: { app: Pick<ProjectCalls, "rpc">; guest: Guest; onFailure: (message: string) => void }): JSX.Element => {
  const [knock, setKnock] = createSignal<OpenKnock | null>(null);
  const [shared, setShared] = createSignal<ShareCopy | null>(null);
  const [cause, setCause] = createSignal<string | null>(null);
  const { rail } = useConnectedProject();
  const now = useDisplayNow(() => shared() !== null);

  const call = async <T,>(pending: Promise<T>): Promise<T | undefined> => {
    try {
      return await pending;
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      props.onFailure(plainFailure(error));
    }
  };

  createEffect(() => props.guest.link, link => {
    void call(props.app.rpc("share.open", { link })).then(opened => { if (opened) setKnock(opened); });
  });

  createEffect(() => knock()?.state === "accepted" ? props.guest.link : null, link => {
    setShared(null);
    setCause(null);

    if (link === null) return;

    return followCopy(props.app, link, { copy: copied => { setCause(null); setShared(copied); }, cause: setCause });
  });

  const cancel = async () => {
    const withdrawn = await call(props.app.rpc("share.withdraw", { link: props.guest.link }));

    if (withdrawn) setKnock(withdrawn);
  };

  const open = (name: string) => {
    const node = rail.nodes.find(each => each.name === name);

    if (node) rail.select(node.id, "open");
    else props.onFailure(copy.alertAgentGone);
  };

  return <>
    <Show when={knock()}>{open => <Show when={open().state !== "accepted"}>
      <KnockWait knock={open()} workstream={props.guest.workstream} onCancel={cancel} />
    </Show>}</Show>
    <Show when={!shared() && cause()}>{why => <SharedEmpty workstream={props.guest.workstream} cause={why()} />}</Show>
    <Show when={shared()}>{copied => <SharedRows shared={copied()} login={props.guest.login} now={now()} onOpen={open} />}</Show>
  </>;
};
