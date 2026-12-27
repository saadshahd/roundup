import type { Event as DaemonEvent } from "@contracts/Event";

const HEAD_BYTES = 9;

export type StreamMessage = Uint8Array | DaemonEvent | string | number | { readonly [name: string]: StreamMessage | null };

const encode = (message: StreamMessage): Uint8Array => {
  const bytes = message instanceof Uint8Array ? message : new TextEncoder().encode(JSON.stringify(message));
  const framed = new Uint8Array(HEAD_BYTES + bytes.byteLength);

  framed[0] = message instanceof Uint8Array ? 0 : 1;
  new DataView(framed.buffer).setBigUint64(1, BigInt(bytes.byteLength), true);
  framed.set(bytes, HEAD_BYTES);

  return framed;
};

export const batchOf = (...messages: readonly StreamMessage[]): Promise<ArrayBuffer> => new Blob(messages.map(message => encode(message).slice())).arrayBuffer();

export const heldReads = () => {
  const waiting: StreamMessage[] = [];
  let wake = () => {};

  return {
    send: async (...messages: readonly StreamMessage[]) => {
      waiting.push(...messages);
      wake();
      await new Promise(resolve => setTimeout(resolve, 0));
    },
    read: async () => {
      if (waiting.length === 0) await new Promise<void>(resolve => { wake = resolve; });

      return batchOf(...waiting.splice(0));
    },
  };
};
