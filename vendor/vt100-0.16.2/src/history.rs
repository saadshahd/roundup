use std::collections::VecDeque;

use crate::row::Row;

/// Cells one block holds. Small blocks keep the history from growing by
/// copying itself, which leaves megabytes behind in the allocator.
const BLOCK_CELLS: usize = 2048;

/// The rows that scrolled off, oldest first. Rows share blocks of cells, and
/// each leaves out its blank tail, so a short line costs what it printed.
#[derive(Clone, Debug, Default)]
pub struct History {
    blocks: VecDeque<Block>,
    /// How many blocks have left the front.
    left: usize,
    rows: VecDeque<Entry>,
    /// The last block that emptied, ready to hold the next rows.
    spare: Vec<crate::Cell>,
}

#[derive(Clone, Debug)]
struct Block {
    cells: Vec<crate::Cell>,
    rows: usize,
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    /// Counted from the first block ever filled.
    block: usize,
    start: usize,
    kept: u16,
    cols: u16,
    wrapped: bool,
    source: Option<u64>,
}

impl History {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn push(&mut self, row: &Row) {
        let kept = row.without_blank_tail();
        let fits = self.blocks.back().is_some_and(|block| {
            block.cells.len() + kept.len() <= block.cells.capacity()
        });
        if !fits {
            let mut cells = std::mem::take(&mut self.spare);
            cells.reserve_exact(kept.len().max(BLOCK_CELLS));
            self.blocks.push_back(Block { cells, rows: 0 });
        }
        let block = self.left + self.blocks.len() - 1;
        // the lines above leave a block to fill
        let last = self.blocks.back_mut().unwrap();
        self.rows.push_back(Entry {
            block,
            start: last.cells.len(),
            // a row holds at most `cols` cells, and `cols` is a u16
            kept: kept.len().try_into().unwrap(),
            cols: row.cols(),
            wrapped: row.wrapped(),
            source: row.source,
        });
        last.cells.extend_from_slice(kept);
        last.rows += 1;
    }

    pub fn keep_newest(&mut self, len: usize) {
        while self.rows.len() > len {
            self.rows.pop_front();
            let Some(oldest) = self.blocks.front_mut() else {
                return;
            };
            oldest.rows -= 1;
            if oldest.rows == 0 {
                if let Some(mut emptied) = self.blocks.pop_front() {
                    self.left += 1;
                    emptied.cells.clear();
                    self.spare = emptied.cells;
                }
            }
        }
    }

    /// The rows from the `skip`th oldest on, each rebuilt at its full width.
    pub fn rows(&self, skip: usize) -> impl Iterator<Item = Row> + '_ {
        self.rows.iter().skip(skip).map(|entry| {
            Row::from_kept(
                self.kept(entry),
                entry.cols,
                entry.wrapped,
                entry.source,
            )
        })
    }

    pub fn cell(&self, row: usize, col: u16) -> Option<&crate::Cell> {
        let entry = self.rows.get(row)?;
        self.kept(entry)
            .get(usize::from(col))
            .or_else(|| (col < entry.cols).then_some(&crate::cell::BLANK))
    }

    fn kept(&self, entry: &Entry) -> &[crate::Cell] {
        let cells = &self.blocks[entry.block - self.left].cells;
        &cells[entry.start..entry.start + usize::from(entry.kept)]
    }
}
