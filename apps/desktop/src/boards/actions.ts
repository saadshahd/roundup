import type { RailNode } from "@contracts/agent/RailNode";
import { createSignal } from "solid-js";
import { copy } from "./copy";
import { boardAgentKey } from "./open";
import type { ConnectedProject } from "../state/connectedProject";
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

  const requestText = async (request: string) => {
    const selected = input.surface()?.selected() ?? [];

    return selected.length > 0
      ? askPrompt(request, await scope(selected))
      : drawPrompt(
          request,
          input.home(),
          input.session().revision(),
          input.surface()?.inView() ?? [],
        );
  };

  const send = async (agent: string, request: string) =>
    input.session().prompt(agent, await requestText(request));

  const polish = async (agent: RailNode) => {
    const elements = input.surface()?.selected() ?? [];

    const rough = input
      .session()
      .items()
      .filter((item) => elements.some((element) => element.id === item.id));

    await input
      .session()
      .startPolish(
        agent.id,
        agent.name,
        rough,
        polishPrompt(await scope(elements)),
      );
  };

  return { requestText, send, polish };
};

const NEW_BOARD_AGENT = "board-agent:new";

export const boardAgentPicker = (input: {
  connected: ConnectedProject;
  home: () => string;
  askable: () => readonly RailNode[];
  session: () => BoardSession;
  requestText: (request: string) => Promise<string>;
  send: (agent: string, request: string) => Promise<boolean>;
}) => {
  const key = () => boardAgentKey(input.connected.project.path, input.home());
  const [ownId, setOwnId] = createSignal(localStorage.getItem(key()));
  const [picked, setPicked] = createSignal<string | null>(null);

  const ownLive = () =>
    input.askable().find((node) => node.id === ownId()) ?? null;

  const options = () => {
    const live = ownLive();

    return [
      live
        ? { value: live.id, label: live.name }
        : { value: NEW_BOARD_AGENT, label: copy.newBoardAgent },
      ...input
        .askable()
        .filter((node) => node !== live)
        .map((node) => ({ value: node.id, label: node.name })),
    ];
  };

  const preferred = () => {
    const last = picked() ?? input.session().agentAsked();

    return last === null || last === ownId()
      ? (ownLive()?.id ?? NEW_BOARD_AGENT)
      : last;
  };

  const startOwn = async (request: string) => {
    try {
      const node = await input.connected.app.rpc("agent.spawn", {
        cwd: input.connected.project.path,
        parent: input.home(),
        name: copy.boardAgent,
        prompt: await input.requestText(request),
        model: null,
        effort: null,
      });

      localStorage.setItem(key(), node.id);
      setOwnId(node.id);
      setPicked(node.id);
    } catch {
      input.session().say(copy.boardAgentFailed);
    }
  };

  const sendTo = (value: string, request: string) => {
    if (value === NEW_BOARD_AGENT) return startOwn(request);

    setPicked(value);

    return input.send(value, request);
  };

  return { options, preferred, sendTo };
};
