import { createSignal } from "solid-js";

const [shelfSliding, setShelfSliding] = createSignal(false, { ownedWrite: true });

export { shelfSliding, setShelfSliding };
