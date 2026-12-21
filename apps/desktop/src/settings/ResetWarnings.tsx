import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { Icon } from "../ink/Icon";
import { appSettings } from "./preferences";
import { resetWarnings } from "./warnings";

/** U7157d: the one row that makes every question ask again; it says how many are skipped, or that none are. */
export const ResetWarnings = (props: { onFailure: (failure: string | null) => void }) => (
  <div class="settings-field"><div class="settings-caption"><span class="settings-field-caption">{copy.skippedCount(appSettings().suppressed.length)}</span><span class="settings-hint">{copy.skippedHint(appSettings().suppressed.length)}</span></div><BusyButton kind="icon" class="word settings-reset-button" aria-label={copy.resetWarnings} disabled={appSettings().suppressed.length === 0} busyLabel={copy.resetting} onClick={() => resetWarnings().then(props.onFailure)}><Icon name="rotate-ccw" /></BusyButton></div>
);
