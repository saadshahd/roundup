import type { Terminal } from "@xterm/xterm";

/**
 * The Daemon answers a program's colour query, DA1 and XTVERSION, shown or not; a second reply from here would reach the program twice,
 * and xterm.js would name itself beside herdr-core's Ghostty.
 */
export const refuseDaemonReplies = (terminal: Terminal): (() => void) => {
  const handlers = [
    terminal.parser.registerOscHandler(10, (data) => data === "?"),
    terminal.parser.registerOscHandler(11, (data) => data === "?"),
    terminal.parser.registerCsiHandler({ final: "c" }, () => true),
    terminal.parser.registerCsiHandler({ prefix: ">", final: "q" }, () => true),
  ];

  return () => handlers.forEach(handler => handler.dispose());
};
