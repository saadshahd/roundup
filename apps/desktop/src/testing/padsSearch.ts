/** Page script for the browser lanes: the Pads tab lists no other Pad until its count line opens the search (PA6). Wait for `.pads-count-line` first. */
export const openPadsSearch = `(() => { const line = document.querySelector('.pads-tab .pads-count-line'); if (line?.getAttribute('aria-expanded') === 'false') line.click(); return !!line; })()`;
