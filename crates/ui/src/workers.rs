//! Coalescing single-thread background executors.
//!
//! Watcher-triggered reload checks and folder recounts are recurring
//! background jobs where only the latest submission matters: while one
//! job runs, newer submissions replace any pending one instead of
//! queueing (and stacking threads). Each mailbox owns one worker thread
//! for the process lifetime and survives panicking jobs.
//!
//! Foreground work (navigation scans, launches, file operations) stays
//! on dedicated spawns: a scan stuck in the kernel on a sleeping drive
//! must never occupy a shared pool slot that navigation needs.

use std::sync::{Arc, Condvar, Mutex, OnceLock};

type Job = Box<dyn FnOnce() + Send>;

pub struct Mailbox {
    inner: Arc<(Mutex<Option<Job>>, Condvar)>,
}

impl Mailbox {
    fn new() -> Self {
        let inner = Arc::new((Mutex::new(None), Condvar::new()));
        let worker = inner.clone();
        std::thread::spawn(move || {
            loop {
                let job = {
                    let (lock, cvar) = &*worker;
                    let mut slot = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    while slot.is_none() {
                        slot = cvar
                            .wait(slot)
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                    }
                    slot.take().expect("job present after wait")
                };
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            }
        });
        Self { inner }
    }

    /// Submit `job`, replacing any not-yet-started job. The replaced
    /// job's captures are dropped without running.
    pub fn submit(&self, job: impl FnOnce() + Send + 'static) {
        let (lock, cvar) = &*self.inner;
        let mut slot = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = Some(Box::new(job));
        cvar.notify_one();
    }
}

/// Fingerprint-compared watcher reload checks (one at a time; the
/// latest submission wins).
pub fn quiet_reload_mailbox() -> &'static Mailbox {
    static MAILBOX: OnceLock<Mailbox> = OnceLock::new();
    MAILBOX.get_or_init(Mailbox::new)
}

/// Folder child-count passes (one at a time; the latest wins).
pub fn recount_mailbox() -> &'static Mailbox {
    static MAILBOX: OnceLock<Mailbox> = OnceLock::new();
    MAILBOX.get_or_init(Mailbox::new)
}
