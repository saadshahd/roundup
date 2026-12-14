/** The page script that lists how the open dialog `selector` fails to fit the window: its Close outside the viewport, the dialog taller than the window, or other than one scroll container. */
export const dialogFit = (selector: string): string => `(() => {
    const dialog = document.querySelector(${JSON.stringify(selector)});
    const close = [...dialog.querySelectorAll('button')].find(button => /close/i.test(button.getAttribute('aria-label') ?? button.textContent));
    const box = close.getBoundingClientRect();
    const frame = dialog.getBoundingClientRect();
    const scrollers = [dialog, ...dialog.querySelectorAll('*')].filter(el => /auto|scroll/.test(getComputedStyle(el).overflowY) && el.scrollHeight > el.clientHeight).length;
    const failed = [];
    if (!(box.top >= 0 && box.bottom <= innerHeight && box.left >= 0 && box.right <= innerWidth)) failed.push('Close is outside the viewport');
    if (!(frame.top >= 0 && frame.bottom <= innerHeight)) failed.push('the dialog is taller than the window');
    if (scrollers !== 1) failed.push('scroll containers: ' + scrollers);
    return failed;
  })()`;
