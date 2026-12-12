import { createEffect, createSignal, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { OpenKnock } from "@contracts/share/OpenKnock";
import type { ShareCopy } from "@contracts/share/ShareCopy";
import type { ProjectCalls } from "../app/seam";
import { plainFailure } from "../app/refusalCopy";
import { useConnectedProject } from "../state/connectedProject";
import { useDisplayNow } from "../state/clock";
import { copy } from "../app/copy";
import { KnockWait } from "./KnockWait";
import { SharedRows } from "./SharedRows";

export type Guest = { link: string; login: string; owner: string; workstream: string };

/** SH29, SH30: the Guest's Knock through one Share link, then the copy it joined; Cancel is the only sender of `share.withdraw`. */
export const GuestShare = (props: { app: Pick<ProjectCalls, "rpc">; guest: Guest; onFailure: (message: string) => void; onOpen: (agent: string) => void }): JSX.Element => {
  const [knock, setKnock] = createSignal<OpenKnock | null>(null);
  const [shared, setShared] = createSignal<ShareCopy | null>(null);
  const { rail } = useConnectedProject();
  const now = useDisplayNow(() => shared() !== null);

  const call = async <T,>(run: () => Promise<T>): Promise<T | undefined> => {
    try {
      return await run();
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      props.onFailure(plainFailure(error));
    }
  };

  createEffect(() => props.guest.link, link => {
    void call(() => props.app.rpc("share.open", { link })).then(opened => { if (opened) setKnock(opened); });
  });

  createEffect(() => knock()?.state === "accepted" ? props.guest.link : null, link => {
    if (link === null) {
      setShared(null);

      return;
    }

    void call(() => props.app.rpc("share.copy", { link })).then(copied => { if (copied) setShared(copied); });
  });

  const cancel = async () => {
    const withdrawn = await call(() => props.app.rpc("share.withdraw", { link: props.guest.link }));

    if (withdrawn) setKnock(withdrawn);
  };

  // A row of the Guest's own names an Agent on this Mac; its Terminal opens as a click on its Rail row does.
  const open = (name: string) => {
    const node = rail.nodes.find(each => each.name === name);

    if (node) rail.select(node.id, "open");
    else props.onFailure(copy.alertAgentGone);
  };

  return <>
    <Show when={knock()}>{open => <Show when={open().state !== "accepted"}>
      <KnockWait knock={open()} workstream={props.guest.workstream} owner={props.guest.owner} onCancel={cancel} />
    </Show>}</Show>
    <Show when={shared()}>{copied => <SharedRows shared={copied()} login={props.guest.login} now={now()} onOpen={open} />}</Show>
  </>;
};
