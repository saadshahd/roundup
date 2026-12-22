import type { Terminal } from "@xterm/xterm";

export const refuseDaemonReplies = (terminal: Terminal): (() => void) => {
  const handlers = [
    terminal.parser.registerOscHandler(10, (data) => data === "?"),
    terminal.parser.registerOscHandler(11, (data) => data === "?"),
    terminal.parser.registerCsiHandler({ final: "c" }, () => true),
    terminal.parser.registerCsiHandler({ prefix: ">", final: "q" }, () => true),
  ];

  return () => handlers.forEach(handler => handler.dispose());
};
