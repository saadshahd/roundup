import { createSignal } from "solid-js";

const [railSliding, setRailSliding] = createSignal(false, { ownedWrite: true });

export { railSliding, setRailSliding };

const [railAtStart, setRailAtStart] = createSignal(false, { ownedWrite: true });

export { railAtStart, setRailAtStart };
