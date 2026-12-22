import { createSignal, flush } from "solid-js";

const HOLD_MS = 150;

const releases = new Set<() => void>();

const [deferred, setDeferred] = createSignal(false);

const [holding, setHolding] = createSignal(false);

export const viewOpening = holding;

const [leaving, setLeaving] = createSignal(false);

export const unmountDeferred = leaving;

export const mountDeferred = deferred;

export const firstScreenDrawn = () => { for (const release of releases) release(); };

export const holdThenCut = (apply: () => void, awaitsView = true, after?: () => void) => {
  if (!("startViewTransition" in document)) { apply(); after?.();

 return; }

  let transition: ViewTransition | undefined;

  if (awaitsView) setHolding(true);

  transition = document.startViewTransition(async () => {
    let release!: () => void;
    const first = new Promise<void>(resolve => { release = resolve; });

    releases.add(release);

    // The press's own task ends before the change applies, so the two do not add up to one long task.
    await new Promise(resolve => setTimeout(resolve));

    setDeferred(awaitsView);
    setLeaving(!awaitsView);

    let threw = false;

    try { apply(); } catch (error) { threw = true; reportError(error); }

    flush();

    if (threw) {
      setDeferred(false);
      setLeaving(false);
    } else if (awaitsView) {
      await new Promise(resolve => setTimeout(resolve));
      setDeferred(false);
      flush();
      await Promise.race([first, new Promise(resolve => setTimeout(resolve, HOLD_MS))]);
    } else requestAnimationFrame(() => requestAnimationFrame(() => setLeaving(false)));


    releases.delete(release);

    if (awaitsView) { setHolding(false); flush(); }

    // The cut is one frame of the live page; the transition's own frames would repaint the centre and hold `finished` for two more.
    transition?.skipTransition();

    // A task of its own: focusing forces layout, which inside the hold would break CF1a's 50 ms cap.
    if (after) setTimeout(after);
  });
};
