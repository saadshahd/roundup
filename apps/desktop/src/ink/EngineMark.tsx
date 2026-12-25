import { Match, Switch } from "solid-js";
import antigravity from "@lobehub/icons-static-svg/icons/antigravity-color.svg?no-inline";
import claude from "@lobehub/icons-static-svg/icons/claude-color.svg?no-inline";
import openai from "@lobehub/icons-static-svg/icons/openai.svg?no-inline";
import opencode from "@lobehub/icons-static-svg/icons/opencode.svg?no-inline";
import { Icon } from "./Icon";

const COLOURED = new Map([["claude-code", claude], ["agy", antigravity]]);

const IN_TEXT_COLOUR = new Map([["codex", openai], ["opencode", opencode]]);

export const AUTOMATIC = "";

export const EngineMark = (props: { engine: string }) =>
  <Switch fallback={<Icon name="terminal" />}>
    <Match when={props.engine === AUTOMATIC}><Icon name="route" /></Match>
    <Match when={COLOURED.get(props.engine)}>{src => <img class="engine-mark" src={src()} width="16" height="16" alt="" draggable="false" />}</Match>
    <Match when={IN_TEXT_COLOUR.get(props.engine)}>{src => <span class="engine-mark" aria-hidden="true" style={{ "mask-image": `url("${src()}")` }} />}</Match>
  </Switch>;
