import { lazyOnIdle } from "../app/idleChunks";
import { lazy, Loading, Show, untrack } from "solid-js";
import { useConnectedProject } from "../state/connectedProject";
import type { RailMenuModel } from "./menu/model";
import { ModePrompt } from "./OpeningPrompt";
import { SaveAsMode } from "./SaveAsMode";
import "../share/KnockSheet.css";
import { armStartEngine } from "../settings/startEngine";

const AdoptWorktree = lazy(() => import("./AdoptWorktree").then(module => ({ default: module.AdoptWorktree })));

const CreateMode = lazy(() => import("./CreateMode").then(module => ({ default: module.CreateMode })));

const ShareSheet = lazyOnIdle("share.sheet", () => import("../share/ShareSheet").then(module => module.ShareSheet));

const TokensSheet = lazyOnIdle("rail.tokens", () => import("./TokensSheet").then(module => module.TokensSheet));

const KnockSheet = lazyOnIdle("share.knock", () => import("../share/KnockSheet").then(module => module.KnockSheet));

const OpenShareLink = lazyOnIdle("share.open", () => import("../share/OpenShareLink").then(module => module.OpenShareLink));

export type RailDialog =
  | { kind: "create-mode" }
  | { kind: "adopt-worktree" }
  | { kind: "opening-prompt"; id: string }
  | { kind: "save-as-mode"; id: string }
  | { kind: "share"; id: string }
  | { kind: "tokens"; id: string }
  | { kind: "knock"; id: string; name: string }
  | { kind: "open-share-link" };

export const RailDialogs = (props: { dialog: () => RailDialog | null; close: () => void; menu: RailMenuModel; rowElement: (id: string) => HTMLElement | undefined }) => {
  const { rail } = useConnectedProject();
  const rowOf = (id: string) => props.rowElement(id) ?? null;

  const view = (dialog: RailDialog) => {
    switch (dialog.kind) {
      case "create-mode": return <CreateMode finalFocus={rowOf} onClose={() => { armStartEngine(null, ""); props.close(); }} onCreated={(id, request) => {
        props.close();
        const focus = rail.terminalFocus();
        queueMicrotask(() => untrack(() => focus(() => props.rowElement(id)?.focus({ preventScroll: true }))));
        void props.menu.restartMode(id, request);
      }} />;
      case "adopt-worktree": return <AdoptWorktree onClose={props.close} onAdopted={id => {
        props.close();
        queueMicrotask(() => untrack(() => props.rowElement(id)?.focus({ preventScroll: true })));
      }} />;
      case "opening-prompt": return <ModePrompt restart={() => props.menu.restartMode(dialog.id)} id={dialog.id} onClose={props.close} finalFocus={() => rowOf(dialog.id)} />;
      case "knock": return <KnockSheet workstream={dialog.id} name={dialog.name} onClose={props.close} finalFocus={() => rowOf(dialog.id)} />;
      case "open-share-link": return <OpenShareLink onClose={props.close} finalFocus={() => null} />;
      case "share": return <ShareSheet workstream={dialog.id} onClose={props.close} finalFocus={() => rowOf(dialog.id)} />;
      case "tokens": return <TokensSheet workstream={dialog.id} onClose={props.close} finalFocus={() => rowOf(dialog.id)} />;
      case "save-as-mode": return <SaveAsMode id={dialog.id} onClose={props.close} finalFocus={() => rowOf(dialog.id)} />;
    }
  };

  return <Loading><Show when={props.dialog()} keyed>{view}</Show></Loading>;
};
