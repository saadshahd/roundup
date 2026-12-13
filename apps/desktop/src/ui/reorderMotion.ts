export type Curve = [number, number, number, number];

export const durationMs = (name: string, element: Element = document.documentElement) => {
  const value = getComputedStyle(element).getPropertyValue(name).trim();
  const ms = Number.parseFloat(value) * (value.endsWith("ms") ? 1 : 1000);

  return Number.isFinite(ms) ? ms : 0;
};

export const reorderMs = (element: Element) => durationMs("--duration-reorder", element);

export const curveOf = (name: string, element: Element = document.documentElement): Curve => {
  const [a, b, c, d] = (getComputedStyle(element).getPropertyValue(name).match(/-?[\d.]+/g) ?? []).map(Number);

  return [a ?? Number.NaN, b ?? Number.NaN, c ?? Number.NaN, d ?? Number.NaN];
};

export const easingOut = (element: Element = document.documentElement) => getComputedStyle(element).getPropertyValue("--easing-out").trim();

export const easingOutCurve = (element: Element = document.documentElement) => curveOf("--easing-out", element);

export const translateOf = (element: Element) => {
  const [x = "0", y = "0"] = getComputedStyle(element).translate.split(" ");

  return { x: Number.parseFloat(x) || 0, y: Number.parseFloat(y) || 0 };
};

export const glide = (element: HTMLElement, to: { x: number; y: number }, duration: number, easing: string) => {
  const rect = element.getBoundingClientRect();
  const from = translateOf(element);
  const target = `${from.x + to.x - rect.x}px ${from.y + to.y - rect.y}px`;

  if (!duration) {
    element.style.translate = target;

    return Promise.resolve();
  }

  const animation = element.animate({ translate: [`${from.x}px ${from.y}px`, target] }, { duration, easing, fill: "forwards" });

  return new Promise<void>(resolve => { animation.onfinish = () => resolve(); animation.oncancel = () => resolve(); });
};
