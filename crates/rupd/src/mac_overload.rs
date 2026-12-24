use contracts::project::MacLoad;

const SHOW_TIMES: f64 = 8.0;
const CLEAR_TIMES: f64 = 4.0;

#[derive(Default)]
pub(crate) struct Mac {
    latest: Option<MacLoad>,
    pushed: Option<(bool, i64)>,
}

impl Mac {
    pub(crate) fn latest(&self) -> Option<MacLoad> {
        self.latest
    }

    pub(crate) fn set(&mut self, one: f64, five: f64, cores: usize) -> Option<MacLoad> {
        let was = self.latest.is_some_and(|m| m.overloaded);
        let per_core = cores as f64;
        let overloaded = if one <= per_core * CLEAR_TIMES {
            false
        } else if one > per_core * SHOW_TIMES && five > per_core * SHOW_TIMES {
            true
        } else {
            was
        };
        let read = MacLoad {
            load: one,
            cores: cores as u64,
            overloaded,
        };
        self.latest = Some(read);
        let key = (
            overloaded,
            if overloaded {
                (one / per_core).round() as i64
            } else {
                0
            },
        );
        let push = match self.pushed {
            None => true,
            Some((before, _)) if before != overloaded => true,
            Some(last) => overloaded && last != key,
        };
        if push {
            self.pushed = Some(key);
        }
        push.then_some(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ovl1_a_spike_alone_does_not_start_it_and_between_the_limits_nothing_changes() {
        let mut mac = Mac::default();
        assert!(!mac.set(10.0, 10.0, 16).unwrap().overloaded);
        assert!(mac.set(500.0, 20.0, 16).is_none());
        assert!(mac.set(20.0, 500.0, 16).is_none());
        assert!(mac.set(129.0, 129.0, 16).unwrap().overloaded);
        assert!(mac.set(129.0, 129.0, 16).is_none());
        assert!(mac.set(120.0, 20.0, 16).is_none());
        assert!(mac.latest().unwrap().overloaded);
        assert!(!mac.set(64.0, 129.0, 16).unwrap().overloaded);
        assert!(mac.set(100.0, 100.0, 16).is_none());
    }

    #[test]
    fn ovl1_pushes_after_first_read_on_change_and_never_when_calm() {
        let mut mac = Mac::default();
        assert_eq!(mac.latest(), None);
        let first = mac.set(100.0, 100.0, 16).unwrap();
        assert!(!first.overloaded);
        assert_eq!(first.cores, 16);
        assert!(mac.set(30.0, 30.0, 16).is_none());
        assert!(mac.set(200.0, 200.0, 16).unwrap().overloaded);
        assert!(mac.set(100.0, 129.0, 16).unwrap().overloaded);
    }
}
