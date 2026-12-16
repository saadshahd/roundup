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
  [`Board home: ${home}`, `Revision: ${revision}`, `Element ids: ${elements.map(element => element.id).join(", ")}`, `Scene JSON: ${sceneJson(elements)}`, `SVG: ${svg}`].join("\n");

export const askPrompt = (question: string, scope: Scope): string =>
  [
    question,
    body(scope),
    `Answer by element id. Name the ids your answer is about through board.presence { home: "${scope.home}", holding: [<ids>], acting: "answering" }.`,
  ].join("\n");

export const polishPrompt = (scope: Scope): string =>
  [
    "Redraw the selection clean.",
    body(scope),
    `Do it through board.edit with expectedRevision ${scope.revision}: add the clean shapes and delete the selected ones in one edit.`,
  ].join("\n");

export const drawPrompt = (request: string, home: string, revision: number, elements: readonly BoardElement[]): string =>
  [
    request,
    `Board home: ${home}`,
    `Revision: ${revision}`,
    `Scene JSON: ${sceneJson(elements)}`,
    `Draw through board.edit with expectedRevision ${revision}, and for a library shape use place (board.library lists them). Never move or delete an element you do not own.`,
  ].join("\n");
