import { Icon } from "../ink/Icon";
import { IconButton } from "./IconButton";
import { Tip } from "./Tip";

export const PlayMark = (props: { name: string; age?: string | undefined; row: number; column: number; shown: boolean; run: () => void }) => (
  <Tip kind="changing" text={props.age ?? ""} disabled={props.age === undefined}>
    {(trigger) => (
      <IconButton
        {...trigger()}
        bare
        class="play-mark"
        aria-label={props.name}
        data-shown={props.shown ? "" : undefined}
        style={{ "--play-row": props.row, "--play-column": props.column }}
        onMouseDown={(press) => press.preventDefault()}
        onClick={() => props.run()}
      >
        <Icon name="play" filled />
      </IconButton>
    )}
  </Tip>
);
