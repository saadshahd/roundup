import { createSignal } from "solid-js";

const [drawerSliding, setDrawerSliding] = createSignal(false, { ownedWrite: true });

export { drawerSliding, setDrawerSliding };
