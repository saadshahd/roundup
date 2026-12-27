use crate::error::Locked as _;
use base64::Engine as _;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

const MAX_BASE64: usize = 28 * 1024 * 1024;
const MAX_FILE: u64 = 20 * 1024 * 1024;
pub(crate) const MOST: usize = 1000;
const PLACEMENT_KEYS: &[&str] = &["a", "U", "c", "r", "x", "y", "C", "z"];
const APC_START: &[u8] = b"\x1b_G";
const ST: &[u8] = b"\x1b\\";

#[derive(Default)]
struct Assembling {
    keys: Vec<(String, String)>,
    base64: Vec<u8>,
    spoiled: bool,
}

pub(crate) type Fetch =
    Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Option<Vec<u8>>> + Send>> + Send + Sync>;

pub(crate) fn fetch_on(link: Arc<std::sync::Mutex<crate::remote::Link>>) -> Fetch {
    Arc::new(move |path| {
        let conn = link.lock().ok().map(|link| Arc::clone(&link.conn));
        Box::pin(async move {
            let done = conn?
                .exec(&remote_cat(&path), "/", std::time::Duration::from_secs(10))
                .await
                .ok()?;
            (done.code == Some(0)).then_some(done.stdout)
        })
    })
}

pub(crate) fn remote_cat(path: &str) -> Vec<String> {
    let script = format!(
        r#"[ -f "$1" ] && [ ! -L "$1" ] && [ "$(wc -c <"$1")" -le {MAX_FILE} ] && cat "$1""#
    );
    ["sh", "-c", &script, "sh", path]
        .map(str::to_owned)
        .to_vec()
}

pub(crate) struct Cutter {
    dir: PathBuf,
    pending: Vec<u8>,
    assembling: Option<Assembling>,
    paths: VecDeque<(String, PathBuf)>,
    remote: Option<Fetch>,
    unwritten: Unpublished,
    stored: u64,
}

pub(crate) type Unpublished = std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>;

impl Cutter {
    pub(crate) fn open(
        shared: &crate::Shared,
        number: u64,
        remote: Option<Fetch>,
        screen: &std::sync::Mutex<crate::screen::ScreenState>,
    ) -> Result<Self, crate::Error> {
        let unwritten = Arc::clone(&screen.locked("terminal screen lock")?.unpublished);
        let dir = shared.pictures.join(number.to_string());
        Ok(Self::new(dir, remote, unwritten))
    }

    fn new(dir: PathBuf, remote: Option<Fetch>, unwritten: Unpublished) -> Self {
        Self {
            dir,
            remote,
            unwritten,
            stored: 0,
            pending: Vec::new(),
            assembling: None,
            paths: VecDeque::new(),
        }
    }

    pub(crate) async fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        if let Ok(mut pending) = self.unwritten.lock() {
            pending.clear();
        }
        let mut out = Vec::with_capacity(bytes.len());
        let resume = self.pending.len().saturating_sub(1);
        let mut work = std::mem::take(&mut self.pending);
        work.extend_from_slice(bytes);
        let mut at = 0;
        loop {
            let rest = tail(&work, at);
            let Some(start) = find(rest, APC_START).map(|n| at + n) else {
                let keep = if self.assembling.is_some() {
                    partial_start(rest)
                } else {
                    0
                };
                let (pass, pending) = rest.split_at(rest.len() - keep);
                out.extend_from_slice(pass);
                self.pending = pending.to_vec();
                return out;
            };
            out.extend_from_slice(work.get(at..start).unwrap_or_default());
            let from = if start == 0 {
                resume.max(APC_START.len())
            } else {
                start + APC_START.len()
            };
            let Some(end) = find(tail(&work, from), ST).map(|n| from + n) else {
                if work.len() - start > MAX_BASE64 + 4096 {
                    self.assembling = None;
                    return out;
                }
                self.pending = tail(&work, start).to_vec();
                return out;
            };
            let body = work.get(start + APC_START.len()..end).unwrap_or_default();
            out.extend_from_slice(&self.cut(body).await);
            at = end + ST.len();
        }
    }

    async fn cut(&mut self, body: &[u8]) -> Vec<u8> {
        let (head, payload) = match body.iter().position(|b| *b == b';') {
            Some(n) => (body.get(..n).unwrap_or_default(), tail(body, n + 1)),
            None => (body, &[][..]),
        };
        let keys = parse_keys(head);
        let get = |name: &str| {
            keys.iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
        };
        let more = get("m") == Some("1");
        if let Some(mut open) = self.assembling.take() {
            if open.base64.len() + payload.len() > MAX_BASE64 {
                open.spoiled = true;
            } else if !open.spoiled {
                open.base64.extend_from_slice(payload);
            }
            if more {
                self.assembling = Some(open);
                return Vec::new();
            }
            return self.finish(open).await;
        }
        match get("a").unwrap_or("t") {
            "t" | "T" => {
                let open = Assembling {
                    keys,
                    base64: payload.to_vec(),
                    spoiled: payload.len() > MAX_BASE64,
                };
                if more {
                    self.assembling = Some(open);
                    Vec::new()
                } else {
                    self.finish(open).await
                }
            }
            "p" => self.place(&keys),
            "d" => osc("delete", &delete_keys(&keys)),
            _ => Vec::new(),
        }
    }

    async fn finish(&mut self, open: Assembling) -> Vec<u8> {
        let get = |name: &str| {
            open.keys
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
        };
        let medium = get("t").unwrap_or("d");
        if open.spoiled || get("f").unwrap_or("32") != "100" || !matches!(medium, "d" | "f" | "t") {
            return Vec::new();
        }
        let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(&open.base64) else {
            log::warn!("terminal picture: payload is not base64");
            return Vec::new();
        };
        let file =
            (medium != "d").then(|| PathBuf::from(String::from_utf8_lossy(&raw).into_owned()));
        let png = match &file {
            None => raw,
            Some(path) => {
                let read = match &self.remote {
                    None => read_file(path),
                    Some(fetch) if path.is_absolute() => fetch(path.to_string_lossy().into_owned())
                        .await
                        .filter(|bytes| bytes.len() as u64 <= MAX_FILE),
                    Some(_) => None,
                };
                match read {
                    Some(bytes) => bytes,
                    None => return Vec::new(),
                }
            }
        };
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Vec::new();
        }
        if let (Some(path), "t", None) = (&file, medium, &self.remote) {
            let _ = std::fs::remove_file(path);
        }
        let digest: String = Sha256::digest(&png)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let path = self.dir.join(format!("{digest}.png"));
        if let Ok(mut pending) = self.unwritten.lock() {
            pending.push(path.clone());
        }
        if let Err(err) = store(&path, &png) {
            log::warn!("terminal picture: {err}");
            return Vec::new();
        }
        self.stored += png.len() as u64;
        if self.stored > MAX_STORE {
            self.stored = 0;
            trim(&self.dir);
        }
        let id = get("i").unwrap_or("0").to_owned();
        self.paths.retain(|(known, _)| *known != id);
        if self.paths.len() >= MOST {
            self.paths.pop_front();
        }
        self.paths.push_back((id.clone(), path.clone()));
        picture(&id, &path, &open.keys)
    }

    fn place(&self, keys: &[(String, String)]) -> Vec<u8> {
        let id = keys
            .iter()
            .find(|(k, _)| k == "i")
            .map_or("0", |(_, v)| v.as_str());
        match self.paths.iter().find(|(known, _)| known == id) {
            Some((_, path)) => picture(id, path, keys),
            None => Vec::new(),
        }
    }
}

fn read_file(path: &std::path::Path) -> Option<Vec<u8>> {
    if !path.is_absolute() {
        return None;
    }
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    std::fs::read(path).ok()
}

fn picture(id: &str, path: &std::path::Path, keys: &[(String, String)]) -> Vec<u8> {
    let p = keys
        .iter()
        .find(|(k, _)| k == "p")
        .map_or("0", |(_, v)| v.as_str());
    let mut fields = format!("i={id};p={p};path={}", path.display());
    for (key, value) in placement(keys) {
        fields.push_str(&format!(";{key}={value}"));
    }
    osc("picture", &[("", fields)])
}

fn placement(keys: &[(String, String)]) -> Vec<(String, String)> {
    keys.iter()
        .filter(|(k, _)| PLACEMENT_KEYS.contains(&k.as_str()))
        .cloned()
        .collect()
}

fn delete_keys(keys: &[(String, String)]) -> Vec<(String, String)> {
    keys.iter()
        .filter(|(k, _)| {
            matches!(k.as_str(), "d" | "i" | "p") || PLACEMENT_KEYS.contains(&k.as_str())
        })
        .cloned()
        .collect()
}

fn osc(verb: &str, fields: &[(impl AsRef<str>, impl AsRef<str>)]) -> Vec<u8> {
    let mut text = format!("\x1b]7503;{verb}");
    for (key, value) in fields {
        text.push(';');
        if !key.as_ref().is_empty() {
            text.push_str(key.as_ref());
            text.push('=');
        }
        text.push_str(value.as_ref());
    }
    text.push_str("\x1b\\");
    text.into_bytes()
}

fn store(path: &std::path::Path, png: &[u8]) -> std::io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    let dir = path.parent().unwrap_or(path);
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut tmp, png)?;
    tmp.persist(path).map(|_| ()).map_err(|err| err.error)
}

fn parse_keys(head: &[u8]) -> Vec<(String, String)> {
    String::from_utf8_lossy(head)
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

fn tail(bytes: &[u8], from: usize) -> &[u8] {
    bytes.get(from..).unwrap_or_default()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn partial_start(bytes: &[u8]) -> usize {
    (1..APC_START.len())
        .rev()
        .find(|n| {
            APC_START
                .get(..*n)
                .is_some_and(|prefix| bytes.ends_with(prefix))
        })
        .unwrap_or(0)
}

const MAX_STORE: u64 = 64 * 1024 * 1024;
const OSC_START: &[u8] = b"\x1b]7503;";

pub(crate) fn referenced(log: &[u8]) -> std::collections::BTreeMap<String, PathBuf> {
    let mut live = std::collections::BTreeMap::new();
    let mut at = 0;
    while let Some(found) = find(tail(log, at), OSC_START) {
        let from = at + found + OSC_START.len();
        let Some(len) = find(tail(log, from), ST) else {
            break;
        };
        at = from + len + ST.len();
        let body = String::from_utf8_lossy(log.get(from..from + len).unwrap_or_default());
        let mut fields = body.split(';');
        let verb = fields.next().unwrap_or_default();
        let field = |name: &str, fields: &[&str]| {
            fields
                .iter()
                .find_map(|f| f.strip_prefix(name)?.strip_prefix('='))
                .map(str::to_owned)
        };
        let fields: Vec<&str> = fields.collect();
        match verb {
            "picture" => {
                if let (Some(id), Some(path)) = (field("i", &fields), field("path", &fields)) {
                    live.insert(id, PathBuf::from(path));
                }
            }
            "delete" => match field("d", &fields).as_deref() {
                Some("a" | "A") | None if field("i", &fields).is_none() => live.clear(),
                Some("i" | "I") | None => {
                    if let Some(id) = field("i", &fields) {
                        live.remove(&id);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    live
}

pub(crate) fn sweep(dir: &std::path::Path, keep: &[PathBuf]) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !keep.contains(&path) {
            let _ = std::fs::remove_file(&path);
        }
    }
    trim(dir);
}

fn trim(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            let changed = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            Some((changed, meta.len(), entry.path()))
        })
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
    for (_, len, path) in files {
        if total <= MAX_STORE {
            break;
        }
        total -= len;
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        let text: String = include_str!("../tests/fixtures/claude-code-kitty-u1.hex")
            .split_whitespace()
            .collect();
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    async fn cut_in(dir: &tempfile::TempDir, chunk: usize) -> Vec<u8> {
        let mut cutter = Cutter::new(dir.path().to_path_buf(), None, Default::default());
        let mut out = Vec::new();
        let fixture = fixture();
        let first = find(&fixture, APC_START).unwrap() + APC_START.len();
        out.extend(cutter.feed(&fixture[..first]).await);
        for piece in fixture[first..].chunks(chunk) {
            out.extend(cutter.feed(piece).await);
        }
        out
    }

    #[tokio::test]
    async fn u5984c_the_stream_carries_a_path_never_picture_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let whole = cut_in(&dir, usize::MAX).await;
        for size in [1, 7, 4096] {
            assert!(cut_in(&dir, size).await == whole, "chunks of {size}");
        }
        let text = String::from_utf8_lossy(&whole);
        assert_eq!(text.matches("\x1b]7503;picture;").count(), 1);
        assert!(!whole.windows(3).any(|w| w == b"\x1b_G"));
        assert_eq!(text.matches('\u{10eeee}').count(), 300);
        let osc = text.split("\x1b]7503;").nth(1).unwrap();
        let osc = osc.split("\x1b\\").next().unwrap();
        assert!(osc.len() < 512, "{osc}");
        assert!(osc.starts_with("picture;i=7161573;p=0;path="), "{osc}");
        assert!(osc.ends_with(";a=T;U=1;c=60;r=5"), "{osc}");
        let path = osc
            .split("path=")
            .nth(1)
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        let png = std::fs::read(path).unwrap();
        let name: String = Sha256::digest(&png)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            path,
            dir.path().join(format!("{name}.png")).to_str().unwrap()
        );
        assert!(png.starts_with(b"\x89PNG"));
    }

    async fn transmit(cutter: &mut Cutter, medium: char, path: &std::path::Path) -> String {
        let body = base64::engine::general_purpose::STANDARD.encode(path.to_str().unwrap());
        let apc = format!("\x1b_Ga=T,t={medium},f=100,i=3;{body}\x1b\\");
        String::from_utf8(cutter.feed(apc.as_bytes()).await).unwrap()
    }

    #[tokio::test]
    async fn u5984f_a_file_path_is_read_only_where_it_lives() {
        let store = tempfile::tempdir().unwrap();
        let src = tempfile::tempdir().unwrap();
        let png = src.path().join("a.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\nbody").unwrap();
        let mut cutter = Cutter::new(store.path().to_path_buf(), None, Default::default());

        let kept = transmit(&mut cutter, 'f', &png).await;
        assert!(
            kept.starts_with("\x1b]7503;picture;i=3;p=0;path="),
            "{kept}"
        );
        assert!(png.exists(), "a t=f file stays");
        std::fs::remove_file(&png).unwrap();
        let stored = kept
            .split("path=")
            .nth(1)
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        assert!(
            std::fs::read(stored).unwrap().ends_with(b"body"),
            "the store outlives the program's file"
        );

        std::fs::write(&png, b"\x89PNG\r\n\x1a\nbody").unwrap();
        assert!(transmit(&mut cutter, 't', &png).await.contains("path="));
        assert!(!png.exists(), "a t=t file goes once read");

        assert_eq!(
            transmit(&mut cutter, 'f', src.path()).await,
            "",
            "a directory"
        );
        assert_eq!(
            transmit(&mut cutter, 'f', &src.path().join("none.png")).await,
            ""
        );
        let big = src.path().join("big.png");
        std::fs::File::create(&big)
            .unwrap()
            .set_len(MAX_FILE + 1)
            .unwrap();
        assert_eq!(transmit(&mut cutter, 'f', &big).await, "", "over 20 MB");
        let text = src.path().join("t.png");
        std::fs::write(&text, b"not a png").unwrap();
        assert_eq!(transmit(&mut cutter, 'f', &text).await, "", "not an image");
        std::fs::write(&text, b"not a png").unwrap();
        assert_eq!(transmit(&mut cutter, 't', &text).await, "");
        assert!(text.exists(), "a t=t file that is no PNG stays");
        assert_eq!(
            transmit(&mut cutter, 's', &png).await,
            "",
            "shared memory is not read"
        );
    }

    fn machine(
        files: Vec<(&'static str, Vec<u8>)>,
    ) -> (Option<Fetch>, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = std::sync::Arc::clone(&asked);
        let fetch: Fetch = Arc::new(move |path| {
            seen.lock().unwrap().push(path.clone());
            let found = files
                .iter()
                .find(|(name, _)| *name == path)
                .map(|(_, bytes)| bytes.clone());
            Box::pin(std::future::ready(found))
        });
        (Some(fetch), asked)
    }

    #[tokio::test]
    async fn u5984l_a_remote_file_picture_is_fetched_not_skipped() {
        let store = tempfile::tempdir().unwrap();
        let png = b"\x89PNG\r\n\x1a\nremote".to_vec();
        let (files, asked) = machine(vec![
            ("/srv/a.png", png.clone()),
            ("/srv/text.png", b"not a png".to_vec()),
            ("/srv/big.png", vec![0; MAX_FILE as usize + 1]),
        ]);
        let mut cutter = Cutter::new(store.path().to_path_buf(), files, Default::default());
        let local = store.path().join("here.png");
        std::fs::write(&local, &png).unwrap();

        for medium in ['f', 't'] {
            let kept = transmit(&mut cutter, medium, std::path::Path::new("/srv/a.png")).await;
            let stored = kept
                .split("path=")
                .nth(1)
                .unwrap()
                .split(';')
                .next()
                .unwrap();
            assert_eq!(std::fs::read(stored).unwrap(), png, "t={medium}");
        }
        assert_eq!(*asked.lock().unwrap(), ["/srv/a.png", "/srv/a.png"]);
        for path in ["/srv/text.png", "/srv/big.png", "/srv/none.png", "rel.png"] {
            let before = std::fs::read_dir(store.path()).unwrap().count();
            assert_eq!(
                transmit(&mut cutter, 'f', std::path::Path::new(path)).await,
                ""
            );
            assert_eq!(std::fs::read_dir(store.path()).unwrap().count(), before);
        }
        let asked = asked.lock().unwrap().len();
        assert_eq!(
            transmit(&mut cutter, 'f', &local).await,
            "",
            "no file of this Mac"
        );
        assert_eq!(asked, 5, "the relative path was never fetched");
        assert!(
            local.exists(),
            "and a remote t=t file is not deleted from here"
        );
    }

    #[test]
    fn u5984l_the_remote_read_is_a_guarded_cat() {
        let argv = remote_cat("/srv/a b.png");
        assert_eq!(argv.last().unwrap(), "/srv/a b.png");
        assert!(argv[2].contains(r#"[ ! -L "$1" ]"#) && argv[2].ends_with(r#"cat "$1""#));
        assert!(argv[2].contains(&MAX_FILE.to_string()));
    }

    #[tokio::test]
    async fn u5984j_a_delete_names_the_picture_it_removes() {
        let dir = tempfile::tempdir().unwrap();
        let mut cutter = Cutter::new(dir.path().to_path_buf(), None, Default::default());
        for (apc, osc) in [
            ("a=d,d=I,i=5", "a=d;d=I;i=5"),
            ("a=d,d=i,i=5,p=2", "a=d;d=i;i=5;p=2"),
            ("a=d", "a=d"),
        ] {
            let out = cutter
                .feed(format!("a\x1b_G{apc};\x1b\\b").as_bytes())
                .await;
            assert_eq!(out, format!("a\x1b]7503;delete;{osc}\x1b\\b").as_bytes());
        }
    }

    #[tokio::test]
    async fn u5984e_a_delete_drops_the_frame_and_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old.png"), dir.path().join("new.png"));
        for path in [&old, &new] {
            std::fs::write(path, b"png").unwrap();
        }
        let log = format!(
            "\x1b]7503;picture;i=1;p=0;path={};a=T;C=1\x1b\\\x1b]7503;delete;d=I;i=1\x1b\\\x1b]7503;picture;i=2;p=0;path={};a=T\x1b\\",
            old.display(),
            new.display()
        );
        let live = referenced(log.as_bytes());
        assert_eq!(live.len(), 1);
        assert_eq!(live.get("2"), Some(&new));
        sweep(dir.path(), std::slice::from_ref(&new));
        assert!(!old.exists() && new.exists());
    }

    #[tokio::test]
    async fn oe9_a_store_no_snapshot_sweeps_stays_bounded() {
        let dir = tempfile::tempdir().unwrap();
        for old in 0..5 {
            let old = std::fs::File::create(dir.path().join(format!("{old}.png"))).unwrap();
            old.set_len(MAX_FILE).unwrap();
        }
        let mut cutter = Cutter::new(dir.path().to_path_buf(), None, Default::default());
        cutter.stored = MAX_STORE;
        let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nnew");
        let apc = format!("\x1b_Ga=T,f=100,i=1;{png}\x1b\\");
        let new = referenced(&cutter.feed(apc.as_bytes()).await)
            .into_values()
            .next()
            .unwrap();
        assert!(new.exists());
        let kept: u64 = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().metadata().unwrap().len())
            .sum();
        assert!((MAX_FILE..=MAX_STORE).contains(&kept), "{kept}");

        for id in 0..MOST + 50 {
            let apc = format!("\x1b_Ga=t,f=100,i={id};{png}\x1b\\");
            cutter.feed(apc.as_bytes()).await;
        }
        assert_eq!(cutter.paths.len(), MOST);
        assert_eq!(cutter.feed(b"\x1b_Ga=p,i=2;\x1b\\").await, b"");
        assert_ne!(cutter.feed(b"\x1b_Ga=p,i=99;\x1b\\").await, b"");
    }

    #[tokio::test]
    async fn u5984m_a_snapshot_keeps_a_picture_the_stream_is_about_to_reference() {
        let dir = tempfile::tempdir().unwrap();
        let unwritten = Unpublished::default();
        let mut cutter = Cutter::new(dir.path().to_path_buf(), None, unwritten.clone());
        let out = cutter.feed(&fixture()).await;
        let path = referenced(&out).into_values().next().unwrap();
        let pending = unwritten.lock().unwrap().clone();
        assert_eq!(pending, vec![path.clone()]);
        sweep(dir.path(), &pending);
        assert!(path.exists(), "written, not yet logged");
        sweep(dir.path(), std::slice::from_ref(&path));
        assert!(path.exists(), "logged");
        cutter.feed(b"x").await;
        assert!(unwritten.lock().unwrap().is_empty());
        sweep(dir.path(), &[]);
        assert!(!path.exists(), "never published goes");
    }
}
