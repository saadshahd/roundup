use super::*;

pub(crate) fn counted(body: &str, weight: u32) -> String {
    if weight > 1 {
        format!("{body}\n  ({weight} changes)")
    } else {
        body.to_owned()
    }
}

fn compose(
    header: &str,
    entries: &[DigestEntry],
    children: usize,
) -> (String, Vec<DigestEntry>, bool) {
    let full: Vec<DigestEntry> = entries.iter().map(digest::rolled).collect();
    let mut kept: Vec<DigestEntry> = full
        .iter()
        .map(|entry| DigestEntry {
            earlier: Vec::new(),
            ..entry.clone()
        })
        .collect();
    let lines: Vec<usize> = kept
        .iter()
        .map(|entry| 1 + entry_text(entry).len())
        .collect();
    let fit = |reserve: usize| {
        let mut used = header.len() + reserve;
        lines
            .iter()
            .take(children)
            .take_while(|line| {
                used += **line;
                used <= ROLLUP_BYTES
            })
            .count()
    };
    let mut taken = fit(0);
    let mut more = String::new();
    if taken < lines.len() {
        taken = fit(1 + MORE_BYTES + IN_FULL_BYTES);
        let names: Vec<&str> = entries
            .iter()
            .skip(taken)
            .map(|e| e.name.as_str())
            .collect();
        let names = format!("[+{} more: {}]", names.len(), names.join(", "));
        more = format!("\n{}", cut(&names, MORE_BYTES));
    }
    kept.truncate(taken);
    let mut used =
        header.len() + lines.iter().take(taken).sum::<usize>() + more.len() + IN_FULL_BYTES;
    for (entry, full) in kept.iter_mut().zip(&full) {
        let first = full
            .earlier
            .iter()
            .rposition(|answer| {
                used += digest::answers_text(std::slice::from_ref(answer)).len();
                used > ROLLUP_BYTES
            })
            .map_or(0, |cut| cut + 1);
        entry.earlier = full.earlier.iter().skip(first).cloned().collect();
    }
    let mut body = header.to_owned();
    for entry in &kept {
        body.push('\n');
        body.push_str(&entry_text(entry));
    }
    body.push_str(&more);
    let whole = kept == full;
    (body, kept, whole)
}

pub(crate) fn folded(
    newest: &DigestEntry,
    weight: u32,
    older: &[(Message, Payload)],
) -> (String, Payload) {
    let mut entry = newest.clone();
    for (_, payload) in older.iter().rev() {
        entry = digest::replacing(entry, payload.entries().first());
    }
    let mut body = counted(&digest::push_body(&entry), weight);
    if body.len() > ROLLUP_BYTES {
        let ids: Vec<String> = older.iter().map(|(m, _)| format!(" #{}", m.id)).collect();
        let header = format!("{PREFIX} [{weight} earlier updates:{}]", ids.concat());
        let (text, mut kept, _) = compose(&header, &[entry], 1);
        (body, entry) = (text, kept.remove(0));
    }
    let payload = Payload::Digest {
        entries: vec![entry],
        stands_for: weight,
        as_of: Vec::new(),
    };
    (body, payload)
}

pub(crate) fn merged(
    (older, older_payload): (&Message, &Payload),
    (newer, newer_payload): (&Message, &Payload),
) -> (String, Payload) {
    let count = older_payload.weight() + newer_payload.weight();
    let header = format!(
        "{PREFIX} [{count} earlier updates: #{} #{}]",
        older.id, newer.id
    );
    let mut aged: Vec<(u32, DigestEntry)> = newer_payload
        .aged(newer.id)
        .chain(older_payload.aged(older.id))
        .collect();
    aged.sort_by_key(|(as_of, _)| std::cmp::Reverse(*as_of));
    let (mut as_of, mut entries): (Vec<u32>, Vec<DigestEntry>) = (Vec::new(), Vec::new());
    for (at, older) in aged {
        match entries.iter_mut().find(|entry| entry.name == older.name) {
            Some(entry) => *entry = digest::replacing(entry.clone(), Some(&older)),
            None => {
                as_of.push(at);
                entries.push(older);
            }
        }
    }
    let (body, entries, _) = compose(&header, &entries, usize::MAX);
    as_of.truncate(entries.len());
    (
        body,
        Payload::Digest {
            entries,
            stands_for: count,
            as_of,
        },
    )
}

pub(crate) fn rollup_body(
    waiting: &[(String, DigestEntry, u32)],
) -> (String, Payload, Option<String>) {
    let count: u32 = waiting.iter().map(|(_, _, weight)| weight).sum();
    let header = format!("{PREFIX} [{count} updates kept back]");
    let all: Vec<DigestEntry> = waiting
        .iter()
        .rev()
        .map(|(_, entry, _)| entry.clone())
        .collect();
    let (body, entries, whole) = compose(&header, &all, ROLLUP_CHILDREN);
    let full = (!whole).then(|| {
        let texts: Vec<String> = all.iter().map(entry_text).collect();
        format!("{header}\n{}", texts.join("\n"))
    });
    (
        body,
        Payload::Digest {
            entries,
            stands_for: count,
            as_of: Vec::new(),
        },
        full,
    )
}
