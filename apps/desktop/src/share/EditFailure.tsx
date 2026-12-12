import "./share.css";
import type { JSX } from "@solidjs/web";
import type { App } from "../app/seam";
import { CopyButton } from "../ui/CopyButton";
import { copy } from "./copy";

/** SH27: the cause sits beside the field; the field's text stays in the field, and Copy text takes it elsewhere (P11). */
export const EditFailure = (props: { app: Pick<App, "writeClipboardText">; mac: string; text: string; onCopyFailed: (error: Error) => void }): JSX.Element => (
  <p class="share-failure" role="status">
    <span>{copy.unreachableUnsaved(props.mac)}</span>
    <CopyButton app={props.app} text={props.text} onFailure={props.onCopyFailed}>{copy.copyText}</CopyButton>
  </p>
);
