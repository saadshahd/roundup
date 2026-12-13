//! AMG9: the platform's notices of a change the guard reads on: a process forking, executing or
//! exiting in an Agent's tree (macOS kqueue `EVFILT_PROC`, through `nix`'s safe `Kqueue`), and the
//! memory-pressure level changing (`native::Pressure`).

use std::collections::HashSet;

/// Tells `notify` of each change in the trees under the pids given to `track`. Dropping it ends
/// its thread.
pub struct Notifier {
    #[cfg(target_vendor = "apple")]
    kq: std::sync::Arc<nix::sys::event::Kqueue>,
    /// The pids a notice is registered for, shared with the thread that reads the notices.
    #[cfg(target_vendor = "apple")]
    watched: std::sync::Arc<std::sync::Mutex<HashSet<u32>>>,
    #[cfg(target_vendor = "apple")]
    _pressure: native::Pressure,
}

/// Start the platform's notices; `notify` runs off the caller's thread at each one.
pub fn notices(notify: impl Fn() + Send + Sync + 'static) -> std::io::Result<Notifier> {
    #[cfg(target_vendor = "apple")]
    return kq::start(notify);
    #[cfg(not(target_vendor = "apple"))]
    {
        let _ = notify;
        Ok(Notifier {})
    }
}

#[cfg(target_vendor = "apple")]
mod kq {
    use super::*;
    use nix::errno::Errno;
    use nix::sys::event::{EventFilter, EventFlag, FilterFlag, KEvent, Kqueue};
    use std::sync::Arc;

    /// The `EVFILT_USER` ident whose trigger ends the thread.
    const STOP: usize = 0;

    fn change(ident: usize, filter: EventFilter, flags: EventFlag, fflags: FilterFlag) -> KEvent {
        KEvent::new(ident, filter, flags, fflags, 0, 0)
    }

    /// Whether the notice is in place: a pid that already exited has none, and that exit was
    /// itself a change.
    fn register(kq: &Kqueue, event: KEvent) -> bool {
        match kq.kevent(&[event], &mut [], None) {
            Ok(_) => true,
            Err(Errno::ESRCH) => false,
            Err(err) => {
                log::warn!("memory guard: a process notice was not registered: {err}");
                true
            }
        }
    }

    /// Register a notice for `pid` and for each process below it that has none. A pid already in
    /// `seen` has one, and so have the processes below it, which notices of their own keep: a pid
    /// never lists its children twice.
    fn watch_tree(kq: &Kqueue, pid: u32, seen: &mut HashSet<u32>) {
        if !seen.insert(pid) {
            return;
        }
        let placed = register(
            kq,
            change(
                pid as usize,
                EventFilter::EVFILT_PROC,
                EventFlag::EV_ADD | EventFlag::EV_CLEAR,
                FilterFlag::NOTE_FORK | FilterFlag::NOTE_EXEC | FilterFlag::NOTE_EXIT,
            ),
        );
        if !placed {
            seen.remove(&pid);
            return;
        }
        for child in crate::guard::children_of(pid) {
            watch_tree(kq, child, seen);
        }
    }

    pub(super) fn start(notify: impl Fn() + Send + Sync + 'static) -> std::io::Result<Notifier> {
        let notify = Arc::new(notify);
        let pressure = {
            let notify = Arc::clone(&notify);
            native::Pressure::watch(move || notify())
        };
        let kq = Arc::new(Kqueue::new()?);
        kq.kevent(
            &[change(
                STOP,
                EventFilter::EVFILT_USER,
                EventFlag::EV_ADD | EventFlag::EV_CLEAR,
                FilterFlag::empty(),
            )],
            &mut [],
            None,
        )?;
        let waiting = Arc::clone(&kq);
        let watched: Arc<std::sync::Mutex<HashSet<u32>>> = Arc::default();
        let known = Arc::clone(&watched);
        std::thread::Builder::new()
            .name("guard-notices".into())
            .spawn(move || {
                let mut out = [change(
                    STOP,
                    EventFilter::EVFILT_USER,
                    EventFlag::empty(),
                    FilterFlag::empty(),
                )];
                loop {
                    match waiting.kevent(&[], &mut out, None) {
                        Ok(0) | Err(Errno::EINTR) => {}
                        Ok(_) => {
                            let [event] = &out;
                            if event.filter() == Ok(EventFilter::EVFILT_USER) {
                                break;
                            }
                            let pid = event.ident() as u32;
                            let mut seen = known.lock().unwrap_or_else(|e| e.into_inner());
                            if event.fflags().contains(FilterFlag::NOTE_EXIT) {
                                // The notice ends with the process, and its pid may be reused.
                                seen.remove(&pid);
                            }
                            if event.fflags().contains(FilterFlag::NOTE_FORK) {
                                // A fork: the new child is in the tree now; NOTE_TRACK does not
                                // work on macOS, so the parent's children are listed again, and
                                // only a child without a notice is watched.
                                for child in crate::guard::children_of(pid) {
                                    watch_tree(&waiting, child, &mut seen);
                                }
                            }
                            drop(seen);
                            notify();
                        }
                        Err(err) => {
                            log::warn!("memory guard: process notices stopped: {err}");
                            break;
                        }
                    }
                }
            })?;
        Ok(Notifier {
            kq,
            watched,
            _pressure: pressure,
        })
    }

    impl Notifier {
        /// Watch each process in the trees under `roots`; a pid already watched is kept.
        pub fn track(&self, roots: &HashSet<u32>) {
            let mut seen = self.watched.lock().unwrap_or_else(|e| e.into_inner());
            for &pid in roots {
                watch_tree(&self.kq, pid, &mut seen);
            }
        }
    }

    impl Drop for Notifier {
        fn drop(&mut self) {
            let _ = register(
                &self.kq,
                change(
                    STOP,
                    EventFilter::EVFILT_USER,
                    EventFlag::empty(),
                    FilterFlag::NOTE_TRIGGER,
                ),
            );
        }
    }
}

#[cfg(not(target_vendor = "apple"))]
impl Notifier {
    /// Linux has no notice for a process in a tree starting or ending; the 30 s repair timer reads.
    pub fn track(&self, _roots: &HashSet<u32>) {}
}

#[cfg(test)]
mod tests {
    #[cfg(target_vendor = "apple")]
    use super::*;
    #[cfg(target_vendor = "apple")]
    use std::sync::mpsc;
    #[cfg(target_vendor = "apple")]
    use std::time::Duration;

    /// AMG9: a process starting in a tracked tree is a platform notice, within 1 s.
    #[cfg(target_vendor = "apple")]
    #[test]
    fn amg9_a_process_start_in_a_tracked_tree_is_noticed_within_1_s() {
        let (tx, rx) = mpsc::channel();
        let notifier = notices(move || {
            let _ = tx.send(());
        })
        .unwrap();
        notifier.track(&HashSet::from([std::process::id()]));
        let mut child = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(1)).is_ok());
        child.wait().unwrap();
    }
}
