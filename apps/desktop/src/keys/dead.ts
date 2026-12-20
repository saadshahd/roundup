let pressing = false;

export const markDeadKey = (event: KeyboardEvent): void => {
  if (event.key !== "Dead") return;

  pressing = true;
  setTimeout(() => { pressing = false; }, 0);
};

export const deadKeyPressing = (): boolean => pressing;
