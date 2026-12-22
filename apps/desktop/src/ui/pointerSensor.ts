import { PointerActivationConstraints, PointerSensor, type Draggable } from "@dnd-kit/dom";
import { makeEventListener } from "@solid-primitives/event-listener";

const PRESS_DRAG_PX = 4;

class InterruptiblePointerSensor extends PointerSensor {
  private stopBlur: (() => void) | undefined;

  protected override handlePointerDown(event: PointerEvent, source: Draggable, options: Parameters<PointerSensor["bind"]>[1]) {
    const previous = this.controller;

    super.handlePointerDown(event, source, options);

    if (!this.controller || this.controller === previous) return;
    const owner = event.view ?? window;
    const cancel = (event: Event) => this.handleCancel(event);

    this.stopBlur = makeEventListener(owner, "blur", cancel);
  }

  protected override handleStart(source: Draggable, event: PointerEvent) {
    super.handleStart(source, event);

    if (!this.controller) this.cleanup();
  }

  protected override cleanup() {
    this.stopBlur?.();
    this.stopBlur = undefined;
    super.cleanup();
  }
}

const CONTROLS = ["input:not([disabled])", "select:not([disabled])", "textarea:not([disabled])", "button:not([disabled])", "a[href]", "[contenteditable]:not([contenteditable=false])", "[role=checkbox]", "[data-no-drag]"].join(", ");

const onControl = (event: PointerEvent, source: Draggable) => {
  const control = event.target instanceof Element ? event.target.closest(CONTROLS) : null;

  return control !== null && control !== source.element && control !== source.handle && !control.matches("[data-drag-surface]");
};

export const pointerSensor = () => ({ ...PointerSensor.configure({ activationConstraints: [new PointerActivationConstraints.Distance({ value: PRESS_DRAG_PX })], preventActivation: onControl }), plugin: InterruptiblePointerSensor });
