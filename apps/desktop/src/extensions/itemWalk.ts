import { flush } from "solid-js";

type Walked = { section: () => HTMLElement | undefined; chosen: () => string | undefined; move: (by: 1 | -1) => void; choose: (id: string) => void };

export const itemWalk = ({ section, chosen, move, choose }: Walked) => {
  const faces = () => [...section()?.querySelectorAll<HTMLElement>("[data-item]") ?? []];
  const faceOf = (id: string | undefined) => faces().find(each => each.dataset.item === id);

  const show = (id: string | undefined) => {
    const face = faceOf(id);

    if (!face) return;

    (face.matches("button") ? face : face.querySelector<HTMLElement>(".panel-row-face"))?.focus({ preventScroll: true });
    face.scrollIntoView({ block: "nearest" });
  };

  return {
    along: (by: 1 | -1) => {
      move(by);
      flush();
      show(chosen());
    },
    across: (by: 1 | -1) => {
      const from = faceOf(chosen())?.getBoundingClientRect();

      if (!from) return;

      const near = faces().flatMap(face => {
        const at = face.getBoundingClientRect();

        return Math.sign(at.left - from.left) === by ? [{ id: face.dataset.item ?? "", far: Math.abs(at.left - from.left) * 2 + Math.abs(at.top - from.top) }] : [];
      }).toSorted((a, b) => a.far - b.far)[0];

      if (!near) return;

      choose(near.id);
      show(near.id);
    },
  };
};
