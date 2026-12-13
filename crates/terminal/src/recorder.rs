use super::*;
use contracts::terminal::KeystrokeSample;

pub(super) type Sample = Arc<Mutex<KeystrokeSample>>;

pub(super) fn clock() -> Arc<dyn Fn() -> f64 + Send + Sync> {
    let origin = std::time::Instant::now();
    Arc::new(move || origin.elapsed().as_secs_f64() * 1000.0)
}

pub(super) struct Recording {
    pub(super) run: String,
    marker: regex::bytes::Regex,
    samples: BTreeMap<String, Sample>,
    tail: Vec<u8>,
}

impl Recording {
    pub(super) fn new(run: &str) -> Result<Self, Error> {
        if run.is_empty()
            || run.len() > 64
            || !run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(invalid("invalid keystroke run identity"));
        }
        let marker = regex::bytes::Regex::new(&format!("\x1b\\]777;{run}-[0-9]{{1,6}}\x07a"))
            .map_err(Error::internal)?;
        Ok(Self {
            run: run.into(),
            marker,
            samples: BTreeMap::new(),
            tail: Vec::new(),
        })
    }

    pub(super) fn receive(&mut self, bytes: &[u8], received: f64) -> Result<Vec<Sample>, Error> {
        let mut queued = Vec::new();
        for found in self.marker.find_iter(bytes) {
            let Ok(token) = String::from_utf8(found.as_bytes().to_vec()) else {
                continue;
            };
            if let Some(sample) = self.samples.get(&token) {
                sample.locked("sample lock")?.ambiguous = true;
                continue;
            }
            if self.samples.len() >= 4096 {
                continue;
            }
            let sample = Arc::new(Mutex::new(KeystrokeSample {
                token: token.clone(),
                received,
                written: None,
                read: None,
                ambiguous: false,
            }));
            self.samples.insert(token, Arc::clone(&sample));
            queued.push(sample);
        }
        Ok(queued)
    }

    pub(super) fn read(&mut self, bytes: &[u8], at: f64) -> Result<(), Error> {
        let previous = self.tail.len();
        self.tail.extend_from_slice(bytes);
        for found in self.marker.find_iter(&self.tail) {
            if found.end() <= previous {
                continue;
            }
            let Ok(token) = std::str::from_utf8(found.as_bytes()) else {
                continue;
            };
            if let Some(sample) = self.samples.get(token) {
                let mut sample = sample.locked("sample lock")?;
                if sample.read.is_some() {
                    sample.ambiguous = true;
                }
                sample.read = Some(at);
            }
        }
        if self.tail.len() > 100 {
            self.tail.drain(..self.tail.len() - 100);
        }
        Ok(())
    }

    pub(super) fn samples(&self) -> Result<Vec<KeystrokeSample>, Error> {
        self.samples
            .values()
            .map(|sample| Ok(sample.locked("sample lock")?.clone()))
            .collect()
    }
}
