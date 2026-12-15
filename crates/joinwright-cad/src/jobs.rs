//! Jobs from the server's threads to the one thread that may use FreeCAD.
//!
//! The MCP server answers calls on tokio's threads, but FreeCAD's API may only be used
//! from FreeCAD's main thread. So a tool sends its work as a job through a
//! [`CadHandle`], and FreeCAD's main thread runs it from the [`JobQueue`]: from a Qt
//! timer in the GUI ([`JobQueue::drain`]) or a loop in headless FreeCAD
//! ([`JobQueue::wait_and_drain`]). The tool awaits the job's answer.

use crate::{Cad, CadError};
use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU8, Ordering};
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
/// leaves `WAITING` once: to `STARTED` when the queue picks it up, or to `ABANDONED`
/// when the caller gives up on it first, so an abandoned job never runs.
const WAITING: u8 = 0;
const STARTED: u8 = 1;
const ABANDONED: u8 = 2;

/// A job with its answer channel already inside, so it returns nothing. It catches its
/// own panics, so running it never unwinds.
type Job = Box<dyn FnOnce(&mut dyn Cad) + Send>;

struct Queued {
    job: Job,
    state: Arc<AtomicU8>,
}

impl Queued {
    /// Runs the job unless its caller gave up on it. Says whether it ran.
    fn run(self, cad: &mut dyn Cad) -> bool {
        let picked = self
            .state
            .compare_exchange(WAITING, STARTED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok();
        if picked {
            (self.job)(cad);
        }
        picked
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
    },
    /// Jobs run at once, one at a time, on tokio's blocking threads. For tests.
    Inline(Arc<Mutex<Box<dyn Cad + Send>>>),
}

/// The receiving end, owned by FreeCAD's main thread.
pub struct JobQueue {
    receiver: Receiver<Queued>,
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
            inner: Inner::Queue { sender, pickup },
        },
        JobQueue { receiver },
    )
}

/// Marks a sent job abandoned when its caller stops waiting before it started: after
/// the pickup timeout, or when the call itself is cancelled and this is dropped.
struct Pending(Arc<AtomicU8>);

impl Pending {
    /// Gives up on the job if it hasn't started. Says whether it was given up.
    fn abandon(&self) -> bool {
        self.0
            .compare_exchange(WAITING, ABANDONED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.abandon();
    }
}

fn busy(why: &str) -> CadError {
    CadError::failed(format!(
        "FreeCAD is busy ({why}); wait a little and try again, or ask the user whether FreeCAD is stuck in a dialog"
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
    /// queue is full, or the job wasn't picked up in time), if FreeCAD has stopped, or
    /// if the job panicked.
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
            Inner::Queue { sender, pickup } => {
                let state = Arc::new(AtomicU8::new(WAITING));
                let queued = Queued {
                    job,
                    state: state.clone(),
                };
                match sender.try_send(queued) {
                    Ok(()) => {}
                    Err(TrySendError::Full(_)) => {
                        return Err(busy("too many requests are already waiting"));
                    }
                    Err(TrySendError::Disconnected(_)) => return Err(stopped()),
                }
                let pending = Pending(state);
                match tokio::time::timeout(*pickup, &mut answered).await {
                    Ok(answer) => answer.map_err(|_| stopped())?,
                    Err(_) if pending.abandon() => Err(busy(&format!(
                        "it didn't get to this request within {} seconds",
                        pickup.as_secs()
                    ))),
                    // Picked up just in time: it runs to the end, however long it takes.
                    Err(_) => answered.await.map_err(|_| stopped())?,
                }
            }
        }
    }
}

impl JobQueue {
    /// Runs waiting jobs on `cad` until none are left or `budget` has passed, and
    /// returns how many ran. At least one runs if any is waiting, so a small budget
    /// still makes progress. For a timer in FreeCAD's GUI.
    pub fn drain(&self, cad: &mut dyn Cad, budget: Duration) -> usize {
        let started = Instant::now();
        let mut ran = 0;
        loop {
            match self.receiver.try_recv() {
                Ok(queued) => ran += usize::from(queued.run(cad)),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return ran,
            }
            if started.elapsed() >= budget {
                return ran;
            }
        }
    }

    /// Waits up to `wait` for a job, then drains like [`JobQueue::drain`]. Returns how
    /// many ran, or `None` once every [`CadHandle`] is gone and no job can come again.
    /// For the loop in headless FreeCAD.
    pub fn wait_and_drain(
        &self,
        cad: &mut dyn Cad,
        wait: Duration,
        budget: Duration,
    ) -> Option<usize> {
        let first = match self.receiver.recv_timeout(wait) {
            Ok(queued) => queued,
            Err(RecvTimeoutError::Timeout) => return Some(0),
            Err(RecvTimeoutError::Disconnected) => return None,
        };
        let started = Instant::now();
        let ran = usize::from(first.run(cad));
        Some(ran + self.drain(cad, budget.saturating_sub(started.elapsed())))
    }
}
