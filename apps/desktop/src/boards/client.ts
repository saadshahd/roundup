import type { Board } from "@contracts/board/Board";
import type { EditParams } from "@contracts/board/EditParams";
import type { EditResult } from "@contracts/board/EditResult";
import type { PresenceParams } from "@contracts/board/PresenceParams";
import type { ReadParams } from "@contracts/board/ReadParams";
import type { AppSeam, Unsubscribe } from "../app/seam";
import type { Events } from "../app/events";

export type BoardClient = {
  read(params: ReadParams): Promise<Board>;
  edit(params: EditParams): Promise<EditResult>;
  presence(params: PresenceParams): Promise<void>;
  changed(listener: (home: string) => void): Unsubscribe;
};

export const createBoardClient = (app: Pick<AppSeam, "rpc">, events: Events): BoardClient => ({
  read: params => app.rpc("board.read", params),
  edit: params => app.rpc("board.edit", params),
  presence: async params => {
    await app.rpc("board.presence", params);
  },
  changed: listener => events.subscribe(event => {
    if (event.name === "board.changed") listener(event.data.home);
  }),
});
