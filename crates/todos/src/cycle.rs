use std::collections::{HashMap, HashSet};

pub(crate) fn creates_cycle(blockers_of: &HashMap<u32, Vec<u32>>, id: u32, new: &[u32]) -> bool {
    let Ok(cycle) = creates_cycle_with(id, new, |next| {
        Ok::<Vec<u32>, std::convert::Infallible>(
            blockers_of.get(&next).cloned().unwrap_or_default(),
        )
    });
    cycle
}

pub(crate) fn creates_cycle_with<E>(
    id: u32,
    new: &[u32],
    mut blockers_of: impl FnMut(u32) -> Result<Vec<u32>, E>,
) -> Result<bool, E> {
    let mut seen = HashSet::new();
    let mut stack = new.to_vec();
    while let Some(next) = stack.pop() {
        if next == id {
            return Ok(true);
        }
        if seen.insert(next) {
            stack.extend(blockers_of(next)?);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(edges: &[(u32, &[u32])]) -> HashMap<u32, Vec<u32>> {
        edges.iter().map(|(id, b)| (*id, b.to_vec())).collect()
    }

    #[test]
    fn t4_self_block_is_a_cycle() {
        assert!(creates_cycle(&graph(&[]), 1, &[1]));
    }

    #[test]
    fn t4_direct_back_edge_is_a_cycle() {
        assert!(creates_cycle(&graph(&[(2, &[1])]), 1, &[2]));
    }

    #[test]
    fn t4_transitive_back_edge_is_a_cycle() {
        assert!(creates_cycle(&graph(&[(2, &[1]), (3, &[2])]), 1, &[3]));
    }

    #[test]
    fn t4_diamond_is_not_a_cycle() {
        let g = graph(&[(2, &[1]), (3, &[1]), (4, &[2, 3])]);
        assert!(!creates_cycle(&g, 5, &[4, 1]));
    }

    #[test]
    fn t4_existing_cycle_elsewhere_does_not_loop_forever() {
        let g = graph(&[(2, &[3]), (3, &[2])]);
        assert!(!creates_cycle(&g, 1, &[2]));
    }
}
