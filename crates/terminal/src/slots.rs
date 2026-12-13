#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    index: u32,
    generation: u32,
}

struct Cell<T> {
    generation: u32,
    live: Option<(u64, T)>,
}

pub(crate) struct Table<T> {
    cells: Vec<Cell<T>>,
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self { cells: Vec::new() }
    }
}

impl<T> Table<T> {
    pub(crate) fn insert(&mut self, number: u64, value: T) -> Slot {
        let taken = self.slot(number).map(|found| found.index as usize);
        let at = taken.or_else(|| self.cells.iter().position(|cell| cell.live.is_none()));
        if let Some((index, cell)) = at.and_then(|at| Some((at, self.cells.get_mut(at)?))) {
            if taken.is_none() {
                cell.generation = cell.generation.wrapping_add(1);
            }
            cell.live = Some((number, value));
            return Slot {
                index: index as u32,
                generation: cell.generation,
            };
        }
        self.cells.push(Cell {
            generation: 0,
            live: Some((number, value)),
        });
        Slot {
            index: self.cells.len() as u32 - 1,
            generation: 0,
        }
    }

    pub(crate) fn slot(&self, number: u64) -> Option<Slot> {
        self.cells.iter().enumerate().find_map(|(index, cell)| {
            let (live, _) = cell.live.as_ref()?;
            (*live == number).then_some(Slot {
                index: index as u32,
                generation: cell.generation,
            })
        })
    }

    pub(crate) fn at(&self, slot: Slot) -> Option<&T> {
        let cell = self.cells.get(slot.index as usize)?;
        (cell.generation == slot.generation)
            .then(|| cell.live.as_ref().map(|(_, value)| value))
            .flatten()
    }

    pub(crate) fn at_mut(&mut self, slot: Slot) -> Option<&mut T> {
        let cell = self.cells.get_mut(slot.index as usize)?;
        (cell.generation == slot.generation)
            .then(|| cell.live.as_mut().map(|(_, value)| value))
            .flatten()
    }

    pub(crate) fn get(&self, number: &u64) -> Option<&T> {
        self.at(self.slot(*number)?)
    }

    pub(crate) fn get_mut(&mut self, number: &u64) -> Option<&mut T> {
        let slot = self.slot(*number)?;
        self.at_mut(slot)
    }

    pub(crate) fn remove(&mut self, number: &u64) -> Option<T> {
        let slot = self.slot(*number)?;
        self.cells
            .get_mut(slot.index as usize)?
            .live
            .take()
            .map(|(_, value)| value)
    }

    pub(crate) fn iter(&self) -> std::vec::IntoIter<(&u64, &T)> {
        let mut live: Vec<_> = self
            .cells
            .iter()
            .filter_map(|cell| cell.live.as_ref().map(|(number, value)| (number, value)))
            .collect();
        live.sort_by_key(|(number, _)| **number);
        live.into_iter()
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &T> {
        self.iter().map(|(_, value)| value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tl8932d_slot_handles_address_live_terminals() {
        let mut table = Table::default();
        let slots: Vec<Slot> = (1..=10).map(|n| table.insert(n, n * 100)).collect();
        for (n, slot) in (1..=10).zip(&slots) {
            assert_eq!(table.at(*slot), Some(&(n * 100)));
        }
        let closed = slots[3];
        assert_eq!(table.remove(&4), Some(400));
        assert_eq!(
            table.at(closed),
            None,
            "a closed Terminal's handle is refused"
        );
        let reused = table.insert(11, 1100);
        assert_eq!(reused.index, closed.index, "the freed slot is reused");
        assert_eq!(
            table.at(closed),
            None,
            "the old handle does not reach the newcomer"
        );
        assert_eq!(table.at(reused), Some(&1100));
        assert_eq!(
            table.iter().map(|(number, _)| *number).collect::<Vec<_>>(),
            [1, 2, 3, 5, 6, 7, 8, 9, 10, 11]
        );
    }
}
