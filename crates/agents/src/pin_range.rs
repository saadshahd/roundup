use contracts::agent::PinCheck;

pub(crate) fn refusal(name: &str, size: usize, verdicts: &[PinCheck]) -> Option<String> {
    let mut outside: Vec<u32> = verdicts
        .iter()
        .map(|verdict| verdict.fact)
        .filter(|fact| *fact == 0 || *fact as usize > size)
        .collect();
    outside.sort_unstable();
    outside.dedup();
    let list = outside
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let (noun, verb) = if outside.len() == 1 {
        ("fact", "is")
    } else {
        ("facts", "are")
    };
    (!outside.is_empty()).then(|| {
        format!("pin {noun} {list} {verb} outside 1 to {size}; {name}'s pin holds {size} facts")
    })
}
