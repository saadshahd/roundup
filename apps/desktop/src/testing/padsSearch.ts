export const openPadsSearch = `(() => { const line = document.querySelector('.pads-tab .pads-count-line'); if (line?.getAttribute('aria-expanded') === 'false') line.click(); return !!line; })()`;
