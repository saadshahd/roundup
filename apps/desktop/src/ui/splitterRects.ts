export const rect = (width: number, height = 800) => ({
  x: 0,
  y: 0,
  left: 0,
  top: 0,
  width,
  height,
  right: width,
  bottom: height,
  toJSON() {},
});

export function windowRects(this: HTMLElement) {
  return rect(
    this.matches('[data-slot="resizable-panel"]')
      ? parseFloat(this.style.inlineSize)
      : 1280,
  );
}

export class MousePointerEvent extends MouseEvent {
  constructor(type: string, init?: MouseEventInit) {
    super(type, init);
    Object.defineProperties(this, {
      pointerId: { value: 1 },
      pointerType: { value: "mouse" },
      isPrimary: { value: true },
    });
  }
}
