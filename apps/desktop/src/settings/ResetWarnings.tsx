import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { Icon } from "../ink/Icon";
import { appSettings } from "./preferences";
import { resetWarnings } from "./warnings";

/** U7157d: the one row that makes every question ask again. */
export const ResetWarnings = (props: { onFailure: (failure: string | null) => void }) => (
  <div class="settings-field"><BusyButton kind="icon" class="word settings-reset-button" aria-label={copy.resetWarnings} disabled={appSettings().suppressed.length === 0} busyLabel={copy.resetting} onClick={() => resetWarnings().then(props.onFailure)}><Icon name="rotate-ccw" /></BusyButton></div>
);
