import { render } from "@solidjs/web";
import { createSignal } from "solid-js";
import { Icon } from "../ink/Icon";
import { Dialog } from "../ui/Dialog";
import { IconButton } from "../ui/IconButton";
import { copy } from "./copy";
import "./fullScreen.css";

export const mountFullScreen = (control: HTMLElement, body: HTMLElement, home: HTMLElement) => {
  const [open, setOpen] = createSignal(false);
  let trigger: HTMLElement | undefined;

  const show = (slot: HTMLElement | undefined) => {
    if (!slot) return;
    home.style.minHeight = `${body.offsetHeight}px`;
    slot.append(body);
    body.classList.add("is-full");
    body.dispatchEvent(new CustomEvent("visual-full", { detail: { open: true } }));
  };

  const leave = () => {
    home.style.minHeight = "";
    body.classList.remove("is-full");
    home.append(body);
    body.dispatchEvent(new CustomEvent("visual-full", { detail: { open: false } }));
  };

  const dispose = render(() => (
    <>
      <IconButton bare aria-label={copy.fullScreen} aria-pressed={open() ? "true" : "false"} ref={(element: HTMLElement) => { trigger = element; }} onClick={() => { setOpen(!open()); }}>
        <Icon name="maximize" />
      </IconButton>
      <Dialog.Root open={open()} onOpenChange={({ open: next }) => { if (!next) leave(); setOpen(next); }} finalFocusEl={() => trigger}>
        <Dialog.Content class="visual-full" aria-label={copy.fullScreen} ref={(element: HTMLElement) => { queueMicrotask(() => { if (open()) show(element); }); }}>
          <div class="visual-full-control">
            <IconButton bare aria-label={copy.fullScreen} aria-pressed="true" onClick={() => { leave(); setOpen(false); }}>
              <Icon name="minimize" />
            </IconButton>
          </div>
        </Dialog.Content>
      </Dialog.Root>
    </>
  ), control);

  return () => {
    dispose();

    if (open()) leave();
  };
};
