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

const LIST_BYTES: usize = 2000;
const LINE_CHARS: usize = 80;

pub(crate) fn empty_check(name: &str, facts: &[String]) -> String {
    let mut message = format!(
        "`verdicts` is missing or empty; {name}'s pin holds {} facts; send one verdict per fact, such as [{{\"fact\":1,\"kind\":\"held\"}}]",
        facts.len()
    );
    let mut used = 0;
    for (index, fact) in facts.iter().enumerate() {
        let first = fact.lines().next().unwrap_or("");
        let mut line = format!("{}. ", index + 1);
        line.extend(first.chars().take(LINE_CHARS));
        if first.chars().count() > LINE_CHARS || first.len() < fact.trim_end().len() {
            line.push('…');
        }
        if used + line.len() + 1 > LIST_BYTES {
            message.push_str(&format!("\n… and {} more facts", facts.len() - index));
            break;
        }
        used += line.len() + 1;
        message.push('\n');
        message.push_str(&line);
    }
    message
}
