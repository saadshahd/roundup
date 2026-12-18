import type { BoardElement } from "./excalidraw";
import type { Note } from "./notes";
import { notesPrompt, polishPrompt } from "./prompts";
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

  const polish = async () => {
    const elements = input.surface()?.selected() ?? [];

    const rough = input
      .session()
      .items()
      .filter(item => elements.some(element => element.id === item.id));

    await input.session().startPolish(rough, polishPrompt(await scope(elements)));
  };

  const sendNotes = () =>
    input.session().notes.send(
      async (batch: readonly Note[], live) =>
        notesPrompt(
          input.home(),
          input.session().revision(),
          await Promise.all(
            batch.map(async note => ({
              text: note.text,
              label: note.label,
              scope: await scope(note.ids.flatMap(id => live.get(id) ?? [])),
            })),
          ),
        ),
      async text => (await input.session().deliver(text)) !== null,
    );

  return { polish, sendNotes };
};
