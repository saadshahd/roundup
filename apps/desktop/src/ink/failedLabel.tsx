import type { JSX } from "@solidjs/web";
import { copy } from "./copy";

export const failedLabel = (action: string, cause: string | null | undefined): JSX.Element => <>{copy.failed(action, "")}<span>{cause}</span></>;
