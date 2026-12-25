const boxes = `const middle = el => { const { top, height } = el.getBoundingClientRect(); return top + height / 2; };
    const failed = [];`;

export const lineFit = (line: string, parts: string, height: number): string => `(() => {
    ${boxes}
    const row = document.querySelector(${JSON.stringify(line)});
    if (!row) return ['the line is absent'];
    const drawn = [...row.querySelectorAll(${JSON.stringify(parts)})];
    if (Math.round(row.getBoundingClientRect().height) !== ${height}) failed.push('the line is ' + row.getBoundingClientRect().height + ' px high');
    if (drawn.length < 2) failed.push('parts on the line: ' + drawn.length);
    for (const part of drawn) {
      if (Math.abs(middle(part) - middle(row)) > 1) failed.push(part.className + ' is off the line by ' + Math.round(middle(part) - middle(row)) + ' px');
      if (part.getBoundingClientRect().right > innerWidth) failed.push(part.className + ' is outside the window');
    }
    return failed;
  })()`;

export const columnFit = (rows: string, cells: readonly string[]): string => `(() => {
    ${boxes}
    const all = [...document.querySelectorAll(${JSON.stringify(rows)})];
    if (all.length < 2) failed.push('rows: ' + all.length);
    for (const cell of ${JSON.stringify(cells)}) {
      const drawn = all.map(row => [row, row.querySelector(cell)]);
      if (drawn.some(([, el]) => !el)) { failed.push(cell + ' is absent from a row'); continue; }
      if (new Set(drawn.map(([, el]) => Math.round(el.getBoundingClientRect().left))).size !== 1) failed.push(cell + ' starts at more than one x');
      if (drawn.some(([row, el]) => Math.abs(middle(el) - middle(row)) > 1)) failed.push(cell + ' is off its row');
    }
    return failed;
  })()`;
