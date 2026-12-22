import type { Board } from "@contracts/board/Board";
import type { EditParams } from "@contracts/board/EditParams";
import type { EditResult } from "@contracts/board/EditResult";
import type { LibraryItems } from "@contracts/board/LibraryItems";
import type { PresenceParams } from "@contracts/board/PresenceParams";
import type { Presence } from "@contracts/board/Presence";
import type { BoardReadParams } from "@contracts/board/BoardReadParams";
import type { ReadParams } from "@contracts/board/ReadParams";
import type { AppSeam, Unsubscribe } from "../app/seam";
import type { Events } from "../app/events";

export type BoardClient = {
  read(params: BoardReadParams): Promise<Board>;
  edit(params: EditParams): Promise<EditResult>;
  presence(params: PresenceParams): Promise<void>;
  readPresence(params: ReadParams): Promise<Presence>;
  readLibrary(): Promise<LibraryItems>;
  saveLibrary(library: LibraryItems): Promise<void>;
  changed(listener: (home: string) => void): Unsubscribe;
};

export const createBoardClient = (app: Pick<AppSeam, "rpc">, events: Events): BoardClient => ({
  read: params => app.rpc("board.read", params),
  edit: params => app.rpc("board.edit", params),
  presence: async params => {
    await app.rpc("board.presence", params);
  },
  readPresence: params => app.rpc("board.readPresence", params),
  readLibrary: () => app.rpc("board.readLibrary", null),
  saveLibrary: async library => {
    await app.rpc("board.saveLibrary", library);
  },
  changed: listener => events.subscribe(event => {
    if (event.name === "board.changed") listener(event.data.home);
  }),
});
