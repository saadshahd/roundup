import { untrack } from "solid-js";
import type { SchemeParams } from "@contracts/terminal/SchemeParams";
import type { AppSeam } from "../app/seam";
import { appDark, followAppAppearance } from "../settings/preferences";
import { copy } from "./copy";
import { terminalThemeFor, type TerminalTheme } from "./theme";

export const schemeOf = (dark: boolean, theme: TerminalTheme): SchemeParams => ({
  scheme: dark ? "dark" : "light", background: theme.background, foreground: theme.foreground, cursor: theme.cursor,
  palette: [
    theme.black, theme.red, theme.green, theme.yellow, theme.blue, theme.magenta, theme.cyan, theme.white,
    theme.brightBlack, theme.brightRed, theme.brightGreen, theme.brightYellow,
    theme.brightBlue, theme.brightMagenta, theme.brightCyan, theme.brightWhite,
  ],
});

export const syncTerminalScheme = async (app: AppSeam) => {
  let ended = false;
  let latest = 0;

  const send = async (): Promise<void> => {
    const mine = ++latest;
    const { dark, theme } = untrack(() => ({ dark: appDark(), theme: terminalThemeFor() }));

    try {
      await app.rpc("terminal.scheme", schemeOf(dark, theme));
    } catch (error) {
      if (!ended && mine === latest) console.warn(copy.terminalSchemeNotSent(error instanceof Error ? error.message : String(error)));
    }
  };

  await send();
  const stop = followAppAppearance(() => { void send(); });

  return { stop: () => { ended = true; stop(); } };
};
