import { copy } from "./copy";
import type { BoardElement } from "./excalidraw";

export const sceneJson = (elements: readonly BoardElement[]): string =>
  JSON.stringify(elements.map(element => ({
    id: element.id,
    type: element.type,
    text: element.text,
    x: element.x,
    y: element.y,
    width: element.width,
    height: element.height,
  })));

type Scope = { home: string; revision: number; elements: readonly BoardElement[]; svg: string };

const body = ({ home, revision, elements, svg }: Scope) =>
  copy.promptBody(home, revision, elements.map(element => element.id).join(", "), sceneJson(elements), svg);

export const askPrompt = (question: string, scope: Scope): string =>
  [question, body(scope), copy.askInstruction(scope.home)].join("\n");

export const polishPrompt = (scope: Scope): string =>
  [copy.polishRequest, body(scope), copy.polishInstruction(scope.home, scope.revision, scope.elements.map(element => `"${element.id}"`).join(", "))].join("\n");

export const drawPrompt = (request: string, home: string, revision: number, elements: readonly BoardElement[]): string =>
  [request, copy.drawBody(home, revision, sceneJson(elements)), copy.drawInstruction(revision)].join("\n");
