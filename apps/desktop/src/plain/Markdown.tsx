import { renderMarkdown } from "./renderMarkdown";
import "./styles.css";

export const Markdown = (props: { body: string; class?: string; ref?: (element: HTMLDivElement) => void }) => (
  <div
    class={`markdown ${props.class ?? ""}`.trim()}
    ref={props.ref}
    innerHTML={renderMarkdown(props.body)}
  />
);
