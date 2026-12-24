const INDEX_BITS: u32 = 24;
const GENERATION_SHIFT: u32 = INDEX_BITS;
const FLAG_SHIFT: u32 = 56;
const INDEX_MASK: u64 = (1 << INDEX_BITS) - 1;
const GENERATION_MASK: u64 = 0xffff_ffff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot(u64);

impl Slot {
    pub(crate) const RUNNING: u8 = 1;
    pub(crate) const READ_ONLY: u8 = 1 << 1;

    #[cfg(test)]
    pub(crate) const VACANT: Slot = Slot(INDEX_MASK);

    fn new(index: usize, generation: u32) -> Self {
        Self((index as u64 & INDEX_MASK) | (u64::from(generation) << GENERATION_SHIFT))
    }

    pub(crate) fn index(self) -> usize {
        (self.0 & INDEX_MASK) as usize
    }

    fn generation(self) -> u32 {
        ((self.0 >> GENERATION_SHIFT) & GENERATION_MASK) as u32
    }

    pub(crate) fn with(self, flags: u8) -> Self {
        Self(self.0 | (u64::from(flags) << FLAG_SHIFT))
    }

    pub(crate) fn has(self, flag: u8) -> bool {
        (self.0 >> FLAG_SHIFT) as u8 & flag != 0
    }
}

struct Cell<T> {
    generation: u32,
    live: Option<(u64, T)>,
}

pub(crate) struct Table<T> {
    cells: Vec<Cell<T>>,
    by_number: Vec<u32>,
}

pub(crate) fn put<T: Clone + Default>(array: &mut Vec<T>, number: u64, value: T) {
    let at = number as usize;
    if array.len() <= at {
        array.resize(at + 1, T::default());
    }
    if let Some(cell) = array.get_mut(at) {
        *cell = value;
    }
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self {
            cells: Vec::new(),
            by_number: Vec::new(),
        }
    }
}

impl<T> Table<T> {
    pub(crate) fn insert(&mut self, number: u64, value: T) -> Slot {
        let taken = self.slot(number).map(|found| found.index());
        let at = taken.or_else(|| self.cells.iter().position(|cell| cell.live.is_none()));
        if let Some((index, cell)) = at.and_then(|at| Some((at, self.cells.get_mut(at)?))) {
            if taken.is_none() {
                cell.generation = cell.generation.wrapping_add(1);
            }
            cell.live = Some((number, value));
            let generation = cell.generation;
            self.point(number, Some(index));
            return Slot::new(index, generation);
        }
        self.cells.push(Cell {
            generation: 0,
            live: Some((number, value)),
        });
        self.point(number, Some(self.cells.len() - 1));
        Slot::new(self.cells.len() - 1, 0)
    }

    fn point(&mut self, number: u64, index: Option<usize>) {
        put(
            &mut self.by_number,
            number,
            index.map_or(0, |index| index as u32 + 1),
        );
    }

    pub(crate) fn slot(&self, number: u64) -> Option<Slot> {
        let index = (*self.by_number.get(number as usize)?).checked_sub(1)? as usize;
        let cell = self.cells.get(index)?;
        cell.live.as_ref()?;
        Some(Slot::new(index, cell.generation))
    }

    pub(crate) fn at(&self, slot: Slot) -> Option<&T> {
        let cell = self.cells.get(slot.index())?;
        (cell.generation == slot.generation())
            .then(|| cell.live.as_ref().map(|(_, value)| value))
            .flatten()
    }

    pub(crate) fn at_mut(&mut self, slot: Slot) -> Option<&mut T> {
        let cell = self.cells.get_mut(slot.index())?;
        (cell.generation == slot.generation())
            .then(|| cell.live.as_mut().map(|(_, value)| value))
            .flatten()
    }

    pub(crate) fn get(&self, number: &u64) -> Option<&T> {
        #[cfg(test)]
        tests::GETS.with(|gets| gets.set(gets.get() + 1));
        self.at(self.slot(*number)?)
    }

    pub(crate) fn get_mut(&mut self, number: &u64) -> Option<&mut T> {
        let slot = self.slot(*number)?;
        self.at_mut(slot)
    }

    pub(crate) fn remove(&mut self, number: &u64) -> Option<T> {
        let slot = self.slot(*number)?;
        let (_, value) = self.cells.get_mut(slot.index())?.live.take()?;
        self.point(*number, None);
        Some(value)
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
pub(crate) mod tests {
    use super::*;
    use crate::{Handle, Input, Link, Terminals};
    use std::cell::Cell;
    use std::sync::{Arc, Mutex, OnceLock};

    thread_local! {
        pub(crate) static GETS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        pub(crate) static PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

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
        assert_eq!(reused.index(), closed.index(), "the freed slot is reused");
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

    type Queue = tokio::sync::mpsc::Receiver<Input>;

    async fn live(terminals: &Terminals, owner: &str) -> (String, Queue) {
        let id = terminals.open_read_only(owner, 80, 24).unwrap();
        let conn = Arc::new(
            crate::host::tests::fake_core(Vec::new(), serde_json::json!({"exit_code": 0})).await,
        );
        let stream = conn.attach("t", 80, 24, 0).await.unwrap();
        let (input, queued) = tokio::sync::mpsc::channel(crate::UNREAD_BYTES);
        let (_ended, program_ended) = tokio::sync::watch::channel(false);
        let number: u64 = id.parse().unwrap();
        let mut table = terminals.shared.table().unwrap();
        let entry = table.get_mut(&number).unwrap();
        entry.read_only = false;
        entry.handle = Some(Arc::new(Handle {
            link: Arc::new(Mutex::new(Link {
                conn,
                tx: stream.sender(),
                unsent: None,
            })),
            core_id: "t".to_owned(),
            machine: None,
            input,
            unread: Arc::new(tokio::sync::Semaphore::new(crate::UNREAD_BYTES)),
            ended: program_ended,
            recorder: Arc::new(OnceLock::new()),
            line: crate::draft::Line::new(crate::Draft::Clear),
        }));
        (id, queued)
    }

    fn typed(queue: &mut Queue) -> Vec<u8> {
        let mut bytes = Vec::new();
        while let Ok(Input::Bytes(keys, _, _)) = queue.try_recv() {
            bytes.extend_from_slice(&keys);
        }
        bytes
    }

    #[tokio::test]
    async fn tl9840a_rpc_parses_once_and_replies_skip_the_table() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), rpc::Bus::new()).unwrap();
        let mut queues = Vec::new();
        for _ in 0..16 {
            queues.push(live(&terminals, "9840").await);
        }
        let (id, mut queue) = queues.remove(7);
        let number: u64 = id.parse().unwrap();
        let slot = terminals.slot(&id).unwrap();

        let mut parses = 0;
        for _ in 0..1000 {
            let before = PARSES.with(Cell::get);
            terminals.screen(&id).unwrap();
            parses += PARSES.with(Cell::get) - before;
        }
        assert_eq!(parses, 1000, "screen parses its id once per call");
        let mut parses = 0;
        for _ in 0..1000 {
            let before = PARSES.with(Cell::get);
            terminals.write(&id, b"w").await.unwrap();
            parses += PARSES.with(Cell::get) - before;
            assert_eq!(typed(&mut queue), b"w");
        }
        assert_eq!(parses, 1000, "write parses its id once per call");

        let mut lookups = 0;
        for _ in 0..1000 {
            let before = GETS.with(Cell::get);
            terminals.shared.type_into(slot, number, b"R");
            lookups += GETS.with(Cell::get) - before;
            assert_eq!(typed(&mut queue), b"R", "the reply reaches terminal {id}");
        }
        assert_eq!(lookups, 0, "a queued reply never looks the table up");
        for (other, mut queue) in queues {
            assert!(
                typed(&mut queue).is_empty(),
                "terminal {other} heard nothing"
            );
        }
    }

    #[tokio::test]
    async fn tl9840b_stale_index_is_refused_after_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), rpc::Bus::new()).unwrap();
        let (old, mut old_queue) = live(&terminals, "9840").await;
        let old_number: u64 = old.parse().unwrap();
        let stale = terminals.slot(&old).unwrap();
        assert!(
            terminals
                .shared
                .table()
                .unwrap()
                .remove(&old_number)
                .is_some()
        );

        let (new, mut new_queue) = live(&terminals, "9840").await;
        let new_number: u64 = new.parse().unwrap();
        let live_slot = terminals.slot(&new).unwrap();
        assert_eq!(
            live_slot.index(),
            stale.index(),
            "the new Terminal takes the slot"
        );
        assert_ne!(live_slot.generation(), stale.generation());

        assert!(terminals.screen_at(&old, stale).is_err());
        assert!(terminals.running_at(&old, stale).is_err());
        terminals.shared.type_into(stale, old_number, b"STALE");
        assert!(
            typed(&mut new_queue).is_empty(),
            "the stale reply reached the newcomer"
        );
        assert!(typed(&mut old_queue).is_empty());
        terminals.shared.type_into(live_slot, new_number, b"fresh");
        assert_eq!(typed(&mut new_queue), b"fresh");
        assert!(terminals.screen_at(&new, live_slot).is_ok());
    }
}
