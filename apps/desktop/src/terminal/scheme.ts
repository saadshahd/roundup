import { untrack } from "solid-js";
import type { AppSeam } from "../app/seam";
import { appDark, followAppAppearance } from "../settings/preferences";
import { copy } from "./copy";
import { terminalThemeFor } from "./theme";

/** The Daemon answers a program's colour query for every Terminal, shown or not, so it is told the window's scheme and colours. */
export const syncTerminalScheme = async (app: AppSeam) => {
  let ended = false;
  let latest = 0;

  const send = async (): Promise<void> => {
    const mine = ++latest;
    // The colours as they are now; a switch's effect asks from its apply, which reads nothing it should track.
    const { dark, theme } = untrack(() => ({ dark: appDark(), theme: terminalThemeFor() }));

    try {
      await app.rpc("terminal.scheme", { scheme: dark ? "dark" : "light", background: theme.background, foreground: theme.foreground });
    } catch (error) {
      // A command to the Daemon is not replayed, and a missed colour is cosmetic: the next switch sends again.
      if (!ended && mine === latest) console.warn(copy.terminalSchemeNotSent(error instanceof Error ? error.message : String(error)));
    }
  };

  await send();
  const stop = followAppAppearance(() => { void send(); });

  return { stop: () => { ended = true; stop(); } };
};
