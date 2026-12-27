import type { ITheme } from "@xterm/xterm";
import "../tokens.css";

type SentColour = "background" | "foreground" | "cursor"
  | "black" | "red" | "green" | "yellow" | "blue" | "magenta" | "cyan" | "white"
  | "brightBlack" | "brightRed" | "brightGreen" | "brightYellow" | "brightBlue" | "brightMagenta" | "brightCyan" | "brightWhite";

export type TerminalTheme = ITheme & Required<Pick<ITheme, SentColour>>;

export const terminalThemeFor = (): TerminalTheme => {
  const styles = getComputedStyle(document.documentElement);

  const value = (name: string): string => {
    const colour = styles.getPropertyValue(`--terminal-${name}`).trim();

    return colour.replace(/^#([a-f\d])([a-f\d])([a-f\d])$/i, "#$1$1$2$2$3$3");
  };

  const scrollbarThumb = styles.getPropertyValue("--scrollbar-thumb").trim();

  return {
    background: value("background"), foreground: value("foreground"),
    scrollbarSliderBackground: scrollbarThumb,
    scrollbarSliderHoverBackground: scrollbarThumb,
    scrollbarSliderActiveBackground: scrollbarThumb,
    cursor: value("cursor"), cursorAccent: value("cursor-text"),
    selectionBackground: value("selection"), selectionForeground: value("selection-text"),
    selectionInactiveBackground: value("selection"),
    black: value("black"), red: value("red"), green: value("green"), yellow: value("yellow"),
    blue: value("blue"), magenta: value("magenta"), cyan: value("cyan"), white: value("white"),
    brightBlack: value("bright-black"), brightRed: value("bright-red"), brightGreen: value("bright-green"),
    brightYellow: value("bright-yellow"), brightBlue: value("bright-blue"), brightMagenta: value("bright-magenta"),
    brightCyan: value("bright-cyan"), brightWhite: value("bright-white"),
  };
};

export const nativeThemeFor = (): TerminalTheme => ({
  ...terminalThemeFor(),
  cursor: getComputedStyle(document.documentElement).getPropertyValue("--accent").trim(),
});
