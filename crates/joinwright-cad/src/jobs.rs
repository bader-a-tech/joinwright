//! Jobs from the server's threads to the one thread that may use FreeCAD.
//!
//! The MCP server answers calls on tokio's threads, but FreeCAD's API may only be used
//! from FreeCAD's main thread. So a tool sends its work as a job through a
//! [`CadHandle`], and FreeCAD's main thread runs it from the [`JobQueue`]: from a Qt
//! timer in the GUI ([`JobQueue::drain`]) or a loop in headless FreeCAD
//! ([`JobQueue::wait_and_drain`]). The tool awaits the job's answer.

use crate::{Cad, CadError};
use std::any::Any;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

/// How many jobs may wait at once. More means FreeCAD has fallen far behind, and a new
/// call is refused as busy at once rather than queued.
pub const QUEUE_CAPACITY: usize = 64;

/// How long a job may wait for FreeCAD to pick it up. A job picked up in time may then
/// take as long as it needs.
pub const PICKUP_TIMEOUT: Duration = Duration::from_secs(60);

/// A job's state, shared by the caller waiting for it and the thread that runs it. It
/// leaves `WAITING` once: to `STARTED` when the queue picks it up, or when the caller
/// gives up on it first, to `TIMED_OUT` (FreeCAD didn't pick it up in time) or
/// `ABANDONED` (the call went away), so a job given up on never runs.
const WAITING: u8 = 0;
const STARTED: u8 = 1;
const ABANDONED: u8 = 2;
const TIMED_OUT: u8 = 3;

/// A job with its answer channel already inside, so it returns nothing. It catches its
/// own panics, so running it never unwinds.
type Job = Box<dyn FnOnce(&mut dyn Cad) + Send>;

struct Queued {
    job: Job,
    state: Arc<AtomicU8>,
    /// How many timed-out jobs are still in the queue, shared with every handle.
    stale: Arc<AtomicUsize>,
}

impl Queued {
    /// Runs the job unless its caller gave up on it. Says whether it ran.
    fn run(self, cad: &mut dyn Cad) -> bool {
        match self
            .state
            .compare_exchange(WAITING, STARTED, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => {
                (self.job)(cad);
                true
            }
            Err(TIMED_OUT) => {
                self.stale.fetch_sub(1, Ordering::AcqRel);
                false
            }
            Err(_) => false,
        }
    }
}

/// How the server reaches FreeCAD. Cheap to clone, and every clone reaches the same
/// FreeCAD (or the same fake), so every session sees the same documents.
#[derive(Clone)]
pub struct CadHandle {
    inner: Inner,
}

#[derive(Clone)]
enum Inner {
    /// Jobs go to a queue that FreeCAD's main thread drains.
    Queue {
        sender: SyncSender<Queued>,
        pickup: Duration,
        /// How many jobs in the queue timed out waiting. While any is there, FreeCAD
        /// hasn't taken a job for at least `pickup`.
        stale: Arc<AtomicUsize>,
    },
    /// Jobs run at once, one at a time, on tokio's blocking threads. For tests.
    Inline(Arc<Mutex<Box<dyn Cad + Send>>>),
}

/// The receiving end, owned by FreeCAD's main thread.
pub struct JobQueue {
    receiver: Receiver<Queued>,
    /// Whether a drain is running, so a drain from inside a job runs nothing.
    draining: Cell<bool>,
}

/// Marks a [`JobQueue`] as draining while it lives, and clears the mark when dropped.
struct Draining<'a>(&'a Cell<bool>);

impl Drop for Draining<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// A handle and the queue it sends to, with [`QUEUE_CAPACITY`] and [`PICKUP_TIMEOUT`].
pub fn queue() -> (CadHandle, JobQueue) {
    queue_with(QUEUE_CAPACITY, PICKUP_TIMEOUT)
}

/// A handle and its queue, holding at most `capacity` waiting jobs (at least one), each
/// of which fails as busy if it isn't picked up within `pickup`.
pub fn queue_with(capacity: usize, pickup: Duration) -> (CadHandle, JobQueue) {
    let (sender, receiver) = std::sync::mpsc::sync_channel(capacity.max(1));
    (
        CadHandle {
            inner: Inner::Queue {
                sender,
                pickup,
                stale: Arc::new(AtomicUsize::new(0)),
            },
        },
        JobQueue {
            receiver,
            draining: Cell::new(false),
        },
    )
}

/// Gives up on a sent job when its caller stops waiting before it started: after the
/// pickup timeout, or when the call itself is cancelled and this is dropped.
struct Pending(Arc<AtomicU8>);

impl Pending {
    /// Gives up on the job, marking it `to`, if it hasn't started. Says whether it was
    /// given up.
    fn abandon(&self, to: u8) -> bool {
        self.0
            .compare_exchange(WAITING, to, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.abandon(ABANDONED);
    }
}

fn busy(why: &str) -> CadError {
    CadError::failed(format!(
        "FreeCAD is busy ({why}); wait a little and try again, or ask the user whether FreeCAD is stuck in a dialog"
    ))
}

fn not_responding(pickup: Duration) -> CadError {
    CadError::failed(format!(
        "FreeCAD is not responding: requests have waited more than {} seconds without being picked up; ask the user whether FreeCAD is stuck in a dialog or a long operation, and try again once it answers",
        pickup.as_secs()
    ))
}

fn panicked(payload: Box<dyn Any + Send>) -> CadError {
    let detail = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic".to_string());
    CadError::failed(format!(
        "Joinwright failed inside while doing this in FreeCAD ({detail}); look at the document again before going on"
    ))
}

/// Wraps `job` so it catches its own panic and sends its answer down `answer`.
fn wrap<T: Send + 'static>(
    job: impl FnOnce(&mut dyn Cad) -> T + Send + 'static,
    answer: oneshot::Sender<Result<T, CadError>>,
) -> Job {
    Box::new(move |cad: &mut dyn Cad| {
        let outcome = catch_unwind(AssertUnwindSafe(|| job(cad))).map_err(panicked);
        let _ = answer.send(outcome);
    })
}

fn stopped() -> CadError {
    CadError::failed("FreeCAD stopped before it answered; ask the user to start it again")
}

impl CadHandle {
    /// A handle that runs every job at once on `cad`, one at a time, so tests need no
    /// FreeCAD and no queue to drain.
    pub fn inline(cad: impl Cad + Send + 'static) -> CadHandle {
        CadHandle {
            inner: Inner::Inline(Arc::new(Mutex::new(Box::new(cad)))),
        }
    }

    /// Runs `job` on FreeCAD's main thread and returns what it returned. Fails with
    /// [`CadErrorKind::Failed`](crate::CadErrorKind::Failed) if FreeCAD is busy (the
    /// queue is full, or the job wasn't picked up in time), not responding (the queue
    /// is full and holds jobs that timed out), if FreeCAD has stopped, or if the job
    /// panicked.
    ///
    /// A job given up on before FreeCAD picked it up (it timed out, or this call was
    /// cancelled) never runs. But one FreeCAD picked up first runs to the end even if
    /// the call is cancelled meanwhile, so after a cancelled call the change may have
    /// been made: read the document before trying again.
    pub async fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut dyn Cad) -> T + Send + 'static,
    ) -> Result<T, CadError> {
        let (answer, mut answered) = oneshot::channel();
        let job = wrap(job, answer);
        match &self.inner {
            Inner::Inline(cad) => {
                let cad = cad.clone();
                tokio::task::spawn_blocking(move || {
                    // A job never panics out of `wrap`, so the lock is never poisoned;
                    // taking it anyway costs nothing.
                    let mut cad = cad.lock().unwrap_or_else(PoisonError::into_inner);
                    job(&mut **cad);
                })
                .await
                .map_err(|_| stopped())?;
                answered.await.map_err(|_| stopped())?
            }
            Inner::Queue {
                sender,
                pickup,
                stale,
            } => {
                let state = Arc::new(AtomicU8::new(WAITING));
                let queued = Queued {
                    job,
                    state: state.clone(),
                    stale: stale.clone(),
                };
                match sender.try_send(queued) {
                    Ok(()) => {}
                    Err(TrySendError::Full(_)) if stale.load(Ordering::Acquire) > 0 => {
                        return Err(not_responding(*pickup));
                    }
                    Err(TrySendError::Full(_)) => {
                        return Err(busy("too many requests are already waiting"));
                    }
                    Err(TrySendError::Disconnected(_)) => return Err(stopped()),
                }
                let pending = Pending(state);
                match tokio::time::timeout(*pickup, &mut answered).await {
                    Ok(answer) => answer.map_err(|_| stopped())?,
                    Err(_) => {
                        // Counted before the job is marked, so the queue can never
                        // take it off the count first.
                        stale.fetch_add(1, Ordering::AcqRel);
                        if pending.abandon(TIMED_OUT) {
                            Err(busy(&format!(
                                "it didn't get to this request within {} seconds",
                                pickup.as_secs()
                            )))
                        } else {
                            // Picked up just in time: it runs to the end, however long
                            // it takes.
                            stale.fetch_sub(1, Ordering::AcqRel);
                            answered.await.map_err(|_| stopped())?
                        }
                    }
                }
            }
        }
    }
}

impl JobQueue {
    /// Marks the queue as draining, or `None` if it already is. A job that lets Qt
    /// run its timers (a progress dialog, a forced redraw) could otherwise drain the
    /// queue from inside itself and run another job in the middle of its transaction.
    fn enter(&self) -> Option<Draining<'_>> {
        if self.draining.replace(true) {
            None
        } else {
            Some(Draining(&self.draining))
        }
    }

    /// Runs waiting jobs on `cad` until none are left or `budget` has passed, and
    /// returns how many ran. At least one runs if a live job is waiting, so a small
    /// budget still makes progress; skipping jobs given up on doesn't count. Called
    /// from inside a job, it runs nothing, returns 0 and leaves the jobs queued. For a
    /// timer in FreeCAD's GUI.
    pub fn drain(&self, cad: &mut dyn Cad, budget: Duration) -> usize {
        let Some(_draining) = self.enter() else {
            return 0;
        };
        self.run_until(cad, Instant::now().checked_add(budget), true)
    }

    /// Waits up to `wait` for a job, runs it, then runs more until `budget`, counted
    /// from when the first came, has passed, never starting one after that. Returns
    /// how many ran, or `None` once every [`CadHandle`] is gone and no job can come
    /// again. Called from inside a job, it returns `Some(0)` at once. For the loop in
    /// headless FreeCAD.
    pub fn wait_and_drain(
        &self,
        cad: &mut dyn Cad,
        wait: Duration,
        budget: Duration,
    ) -> Option<usize> {
        let Some(_draining) = self.enter() else {
            return Some(0);
        };
        let first = match self.receiver.recv_timeout(wait) {
            Ok(queued) => queued,
            Err(RecvTimeoutError::Timeout) => return Some(0),
            Err(RecvTimeoutError::Disconnected) => return None,
        };
        let deadline = Instant::now().checked_add(budget);
        let ran = usize::from(first.run(cad));
        Some(ran + self.run_until(cad, deadline, ran == 0))
    }

    /// Runs waiting jobs until none are left or `deadline` (`None` is never) has
    /// passed, never starting one after it, except that with `must_run` the first live
    /// job runs whatever the time.
    fn run_until(&self, cad: &mut dyn Cad, deadline: Option<Instant>, mut must_run: bool) -> usize {
        let mut ran = 0;
        while must_run || deadline.is_none_or(|deadline| Instant::now() < deadline) {
            match self.receiver.try_recv() {
                Ok(queued) => {
                    if queued.run(cad) {
                        ran += 1;
                        must_run = false;
                    }
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        ran
    }
}
