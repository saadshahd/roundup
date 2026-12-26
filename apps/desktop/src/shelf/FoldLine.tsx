import type { JSX } from "@solidjs/web";
import { Icon } from "../ink/Icon";

export const FoldLine = (props: { open: boolean; controls: string; onToggle: () => void; action?: JSX.Element; children: JSX.Element }) => (
  <div class="shelf-fold">
    <button type="button" class="shelf-line row-wash" data-fold aria-expanded={props.open ? "true" : "false"} aria-controls={props.controls} onClick={() => props.onToggle()}>
      <span class="shelf-line-text">{props.children}</span>
      <Icon name={props.open ? "down" : "right"} />
    </button>
    {props.action}
  </div>
);
