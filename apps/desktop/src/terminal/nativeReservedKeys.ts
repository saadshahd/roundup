import { untrack } from "solid-js";
import { reservedKeysAt, type ReservedKeys } from "../keys/registry";

export type ReservedKeysFeed = {
  read: () => ReservedKeys;
  update: (keys: ReservedKeys) => void;
  restart: () => void;
};

export const createReservedKeysFeed = (focus: Element, send: (keys: ReservedKeys) => void): ReservedKeysFeed => {
  let sent: string | null = null;

  const read = () => reservedKeysAt(focus);

  const update = (keys: ReservedKeys): void => {
    const text = JSON.stringify(keys);

    if (text === sent) return;

    sent = text;
    send(keys);
  };

  return { read, update, restart: () => { sent = null; update(untrack(read)); } };
};
