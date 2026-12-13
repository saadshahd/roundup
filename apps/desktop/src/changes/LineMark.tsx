import { Show } from "solid-js";
import type { CompareTarget } from "@contracts/agent/CompareTarget";
import type { Spotted } from "./diffDraw";
import { RepeatedLines } from "./RepeatedLines";
import { SpotLine } from "./SpotLine";

export const LineMark = (props: { metadata: Spotted; id: string; to: CompareTarget; openAt: ((path: string, at: { side: "new"; line: number }) => void) | undefined }) => <Show when={props.metadata.spot.source.kind === "repeats" && props.metadata.spot.other} fallback={<SpotLine spot={props.metadata.spot} />}>{other => <RepeatedLines id={props.id} other={other()} to={props.to} open={(path, at) => props.openAt?.(path, at)} />}</Show>;
