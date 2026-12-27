const HEAD_BYTES = 9;

const text = new TextDecoder();

function* messagesIn<Message>(batch: ArrayBuffer): Generator<Message> {
  const view = new DataView(batch);

  for (let at = 0; at < batch.byteLength;) {
    const bytes = new Uint8Array(batch, at + HEAD_BYTES, Number(view.getBigUint64(at + 1, true)));

    yield view.getUint8(at) === 0 ? bytes : JSON.parse(text.decode(bytes));
    at += HEAD_BYTES + bytes.byteLength;
  }
}

export const readStream = async <Message>(
  read: (batch: number) => Promise<ArrayBuffer>,
  onMessage: (message: Message) => void,
  onFailure: (cause: unknown) => void,
): Promise<void> => {
  try {
    for (let batch = 0; ; batch += 1) {
      const messages = await read(batch);

      if (messages.byteLength === 0) return;

      for (const message of messagesIn<Message>(messages)) {
        try {
          onMessage(message);
        } catch (cause) {
          onFailure(cause);
        }
      }
    }
  } catch (cause) {
    onFailure(cause);
  }
};
