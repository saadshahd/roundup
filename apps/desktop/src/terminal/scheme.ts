import { untrack } from "solid-js";
import type { AppSeam } from "../app/seam";
import { appDark, followAppAppearance } from "../settings/preferences";
import { copy } from "./copy";
import { terminalThemeFor } from "./theme";

export const syncTerminalScheme = async (app: AppSeam) => {
  let ended = false;
  let latest = 0;

  const send = async (): Promise<void> => {
    const mine = ++latest;
    const { dark, theme } = untrack(() => ({ dark: appDark(), theme: terminalThemeFor() }));

    try {
      await app.rpc("terminal.scheme", { scheme: dark ? "dark" : "light", background: theme.background, foreground: theme.foreground });
    } catch (error) {
      if (!ended && mine === latest) console.warn(copy.terminalSchemeNotSent(error instanceof Error ? error.message : String(error)));
    }
  };

  await send();
  const stop = followAppAppearance(() => { void send(); });

  return { stop: () => { ended = true; stop(); } };
};
