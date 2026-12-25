//! Background jobs and waking the UI. The window draws nothing while idle, so a job that ends
//! has to ask for a frame, and so does time passing ("Scanned 4 min ago").

use super::Worker;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::Thread;
use std::time::{Duration, Instant};

/// Redraw pace while a job runs, so counters move. Nothing on the job screens animates by itself:
/// that would redraw the whole window at the rate of the display.
const BUSY_TICK: Duration = Duration::from_millis(100);
/// How often the ticker looks around while idle; it only redraws every [`IDLE_REDRAW`].
const IDLE_TICK: Duration = Duration::from_secs(20);
const IDLE_REDRAW: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Wake {
    redraw: OnceLock<Box<dyn Fn() + Send + Sync>>,
    ticker: OnceLock<Thread>,
    /// Jobs running right now.
    pub(super) active: AtomicUsize,
}

impl Wake {
    /// Asks the UI for a frame (nothing happens before the window exists).
    pub(super) fn now(&self) {
        if let Some(redraw) = self.redraw.get() {
            redraw();
        }
    }
}

/// Counts a job as running until it ends, also when it panics.
struct Running(Worker);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.wake.active.fetch_sub(1, Ordering::Relaxed);
        self.0.wake.now();
    }
}

impl Worker {
    /// Runs `job` on its own thread and redraws the UI when it ends.
    pub(super) fn spawn(&self, job: impl FnOnce(&Self) + Send + 'static) {
        self.wake.active.fetch_add(1, Ordering::Relaxed);
        let running = Running(self.clone());
        std::thread::spawn(move || job(&running.0));
        if let Some(ticker) = self.wake.ticker.get() {
            ticker.unpark();
        }
    }

    /// Connects the worker to the window: `redraw` must ask for one frame. Also starts the
    /// ticker that keeps counters moving and frees the file index when nobody needs it.
    pub fn start(&self, redraw: impl Fn() + Send + Sync + 'static) {
        if self.wake.redraw.set(Box::new(redraw)).is_err() {
            return;
        }
        let worker = self.clone();
        let ticker = std::thread::spawn(move || {
            let mut drawn = Instant::now();
            loop {
                let busy = worker.wake.active.load(Ordering::Relaxed) > 0;
                if busy || drawn.elapsed() >= IDLE_REDRAW {
                    worker.wake.now();
                    drawn = Instant::now();
                }
                worker.release_unused_index();
                std::thread::park_timeout(if busy { BUSY_TICK } else { IDLE_TICK });
            }
        });
        let _ = self.wake.ticker.set(ticker.thread().clone());
    }
}
