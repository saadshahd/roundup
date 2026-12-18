import type { RailNode } from "@contracts/agent/RailNode";
import type { BoardElement } from "./excalidraw";
import { askPrompt, drawPrompt, polishPrompt } from "./prompts";
import type { BoardSession } from "./session";
import type { SurfaceMount } from "./surface";

export const boardActions = (input: {
  home: () => string;
  session: () => BoardSession;
  surface: () => SurfaceMount | undefined;
}) => {
  const scope = async (elements: readonly BoardElement[]) => ({
    home: input.home(),
    revision: input.session().revision(),
    elements,
    svg: (await input.surface()?.exportSvg(elements)) ?? "",
  });

  /** The prompt for a request: about the selection when one is held, else a request to draw on the elements in view. */
  const requestText = async (request: string) => {
    const selected = input.surface()?.selected() ?? [];

    return selected.length > 0
      ? askPrompt(request, await scope(selected))
      : drawPrompt(request, input.home(), input.session().revision(), input.surface()?.inView() ?? []);
  };

  const send = async (agent: string, request: string) =>
    input.session().prompt(agent, await requestText(request));

  const polish = async (agent: RailNode) => {
    const elements = input.surface()?.selected() ?? [];

    const rough = input
      .session()
      .items()
      .filter((item) => elements.some((element) => element.id === item.id));

    await input.session().startPolish(
      agent.id,
      agent.name,
      rough,
      polishPrompt(await scope(elements)),
    );
  };

  return { requestText, send, polish };
};
