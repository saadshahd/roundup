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

export type NoteScope = { text: string; label: string; scope: Scope };

export const notesPrompt = (home: string, revision: number, notes: readonly NoteScope[]): string =>
  [copy.notesIntro(home, revision), ...notes.map((note, index) => [copy.noteLine(index + 1, note.label, note.text), body(note.scope)].join("\n")), copy.askInstruction(home)].join("\n");

export const notesPreview = (notes: readonly { label: string; ids: readonly string[]; text: string }[]): string =>
  notes.map((note, index) => copy.notePreviewLine(index + 1, note.label, note.ids.join(", "), note.text)).join("\n");

export const polishPrompt = (scope: Scope): string =>
  [copy.polishRequest, body(scope), copy.polishInstruction(scope.home, scope.revision, scope.elements.map(element => `"${element.id}"`).join(", "))].join("\n");
