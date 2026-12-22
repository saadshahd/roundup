import { Show, omit } from "solid-js";
import type { JSX } from "@solidjs/web";
import { ErrorLine } from "./ErrorLine";
import { RecoveryButtons, type Dismissible } from "./recovery";
import "./floatingLine.css";

type Shared = Omit<JSX.HTMLAttributes<HTMLDivElement>, "role" | "children"> & { action?: JSX.Element; children?: JSX.Element };

export const FloatingLine = (props: Shared & ({ status: string | null | false | undefined; message?: never } | (Partial<Dismissible> & { message: string | null | false | undefined; status?: never }))) => {
  // SAFETY: the union only separates a status from a failure; both are read here through the same optional names.
  const local = props as Shared & { status?: string | null | false; message?: string | null | false; dismiss?: () => void; recover?: Dismissible["recover"] };
  const rest = omit(local, "status", "message", "dismiss", "recover", "action", "children", "class");

  return <Show when={local.message || local.status}>{text => <div {...rest} class={`floating-line${local.class ? ` ${local.class}` : ""}`} role={local.message ? undefined : "status"}>
    <Show when={local.message} fallback={<span class="floating-status">{text()}</span>}>{message => <ErrorLine message={message()} />}</Show>
    <div class="floating-actions">{local.children}{local.action}<Show when={local.message}><RecoveryButtons recover={local.recover} dismiss={local.dismiss} report={local.message} /></Show></div>
  </div>}</Show>;
};
