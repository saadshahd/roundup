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

  const deliver = (agent: RailNode | null, text: string) =>
    agent
      ? input.session().prompt(agent.id, text)
      : input.session().startBoardAgent(text);

  const ask = async (agent: RailNode | null, question: string) => {
    const elements = input.surface()?.selected() ?? [];

    await deliver(agent, askPrompt(question, await scope(elements)));
  };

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

  const draw = (agent: RailNode | null, request: string) =>
    deliver(
      agent,
      drawPrompt(
        request,
        input.home(),
        input.session().revision(),
        input.surface()?.inView() ?? [],
      ),
    );

  return { ask, polish, draw };
};
