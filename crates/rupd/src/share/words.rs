use bip39::Language;
use sha2::{Digest, Sha256};

const DOMAIN: &[u8] = b"roundup knock words v1";

pub fn of(message: &[u8]) -> Vec<String> {
    let mut hash = Sha256::new();
    hash.update(DOMAIN);
    hash.update(message);
    let digest = hash.finalize();
    let head = digest
        .iter()
        .take(6)
        .fold(0u64, |acc, byte| (acc << 8) | u64::from(*byte))
        >> 4;
    let list = Language::English.word_list();
    (0..4)
        .rev()
        .filter_map(|i| list.get(((head >> (11 * i)) & 0x7ff) as usize))
        .map(|word| (*word).to_owned())
        .collect()
}
