use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use ring::digest::{SHA256, SHA512, digest};
use ring::signature::{ED25519, UnparsedPublicKey};

const KEY_TYPE: &[u8] = b"ssh-ed25519";
const MAGIC: &[u8] = b"SSHSIG";
const BEGIN: &str = "-----BEGIN SSH SIGNATURE-----";
const END: &str = "-----END SSH SIGNATURE-----";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ed25519Key(Vec<u8>);

pub struct Sshsig {
    pub key: Ed25519Key,
    namespace: Vec<u8>,
    hash: Vec<u8>,
    signature: Vec<u8>,
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn string(&mut self) -> Option<&'a [u8]> {
        let len = u32::from_be_bytes(self.take(4)?.try_into().ok()?);
        self.take(usize::try_from(len).ok()?)
    }
}

fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(bytes);
}

impl Ed25519Key {
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        (bytes.len() == 32).then(|| Self(bytes.to_vec()))
    }

    fn from_blob(blob: &[u8]) -> Option<Self> {
        let mut r = Reader(blob);
        (r.string()? == KEY_TYPE).then_some(())?;
        let key = Self::from_bytes(r.string()?)?;
        r.0.is_empty().then_some(key)
    }

    pub fn from_openssh(line: &str) -> Option<Self> {
        let mut parts = line.split_whitespace();
        (parts.next()?.as_bytes() == KEY_TYPE).then_some(())?;
        Self::from_blob(&STANDARD.decode(parts.next()?).ok()?)
    }

    pub fn to_openssh(&self) -> String {
        format!("ssh-ed25519 {}", STANDARD.encode(self.blob()))
    }

    fn blob(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put(&mut out, KEY_TYPE);
        put(&mut out, &self.0);
        out
    }

    pub fn fingerprint(&self) -> String {
        format!(
            "SHA256:{}",
            STANDARD_NO_PAD.encode(digest(&SHA256, &self.blob()))
        )
    }
}

fn signed_data(namespace: &[u8], hash: &[u8], message: &[u8]) -> Option<Vec<u8>> {
    let hashed = match hash {
        b"sha256" => digest(&SHA256, message),
        b"sha512" => digest(&SHA512, message),
        _ => return None,
    };
    let mut out = MAGIC.to_vec();
    put(&mut out, namespace);
    put(&mut out, b"");
    put(&mut out, hash);
    put(&mut out, hashed.as_ref());
    Some(out)
}

impl Sshsig {
    pub fn from_pem(pem: &str) -> Option<Self> {
        let body = pem.trim().strip_prefix(BEGIN)?.strip_suffix(END)?;
        let blob = STANDARD
            .decode(body.split_whitespace().collect::<String>())
            .ok()?;
        let mut r = Reader(&blob);
        (r.take(MAGIC.len())? == MAGIC).then_some(())?;
        (u32::from_be_bytes(r.take(4)?.try_into().ok()?) == 1).then_some(())?;
        let key = Ed25519Key::from_blob(r.string()?)?;
        let namespace = r.string()?.to_vec();
        r.string()?;
        let hash = r.string()?.to_vec();
        let mut sig = Reader(r.string()?);
        (sig.string()? == KEY_TYPE).then_some(())?;
        let signature = sig.string()?.to_vec();
        Some(Self {
            key,
            namespace,
            hash,
            signature,
        })
    }

    pub fn verify(&self, namespace: &str, message: &[u8]) -> bool {
        self.namespace == namespace.as_bytes()
            && signed_data(&self.namespace, &self.hash, message).is_some_and(|data| {
                UnparsedPublicKey::new(&ED25519, &self.key.0)
                    .verify(&data, &self.signature)
                    .is_ok()
            })
    }
}

#[cfg(test)]
pub fn sign(seed: &[u8; 32], namespace: &str, message: &[u8]) -> (Ed25519Key, String) {
    use ring::signature::{Ed25519KeyPair, KeyPair};
    let pair = Ed25519KeyPair::from_seed_unchecked(seed).expect("a 32-byte seed");
    let key = Ed25519Key::from_bytes(pair.public_key().as_ref()).expect("a 32-byte key");
    let data = signed_data(namespace.as_bytes(), b"sha512", message).expect("sha512");
    let mut sig = Vec::new();
    put(&mut sig, KEY_TYPE);
    put(&mut sig, pair.sign(&data).as_ref());
    let mut blob = MAGIC.to_vec();
    blob.extend_from_slice(&1u32.to_be_bytes());
    put(&mut blob, &key.blob());
    put(&mut blob, namespace.as_bytes());
    put(&mut blob, b"");
    put(&mut blob, b"sha512");
    put(&mut blob, &sig);
    (key, format!("{BEGIN}\n{}\n{END}\n", STANDARD.encode(blob)))
}
