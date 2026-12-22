import { createSignal, Show } from "solid-js";
import { applying } from "../app/pending";
import { useConnectedProject } from "../state/connectedProject";
import { createCutTitle } from "../ui/cutTitle";
import { NameField } from "../ui/NameField";
import { RenameMark } from "../ui/RenameShell";
import { copy } from "./copy";

export const PadReadName = (props: { name: string }) => {
  const cut = createCutTitle(() => props.name);

  return <span {...cut.attrs()} class="pad-head-name">{props.name}</span>;
};

export const PadTitle = (props: {
  name: string;
  incarnation: string;
  onRenamed?: ((name: string) => void) | undefined;
  locked: boolean;
  reload: () => Promise<void>;
  fail: (message: string | null) => void;
  returnFocus: () => void;
}) => {
  const connected = useConnectedProject();
  const cut = createCutTitle(() => props.name);
  const [renaming, setRenaming] = createSignal(false, { ownedWrite: true });

  const rename = async (text: string, base: string, incarnation: string | null) => {
    if (incarnation === null) throw new Error(copy.padRenameVersionMissing);
    const result = await applying(() => connected.app.rpc("pad.rename", { name: base, newName: text, expectedIncarnation: incarnation }));

    if (result.kind !== "applied") throw result.error;
    await props.reload();
    props.onRenamed?.(text);
  };

  const close = (restore = true) => {
    setRenaming(false);

    if (restore) queueMicrotask(props.returnFocus);
  };

  return <Show when={renaming()} fallback={<span {...cut.attrs()} class="pad-head-name" onDblClick={() => setRenaming(props.onRenamed !== undefined && !props.locked)}>{props.name}<RenameMark object={`pad:${props.incarnation}`} /></span>}>
    <NameField object={`pad:${props.incarnation}`} name={props.name} version={() => Promise.resolve(props.incarnation)} commit={rename} close={close} fail={props.fail} />
  </Show>;
};
