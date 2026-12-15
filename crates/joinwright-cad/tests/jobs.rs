//! Jobs sent from the server's threads to the thread that owns the `Cad`.

use joinwright_cad::fake::FakeCad;
use joinwright_cad::jobs::{JobQueue, queue_with};
use joinwright_cad::{CadErrorKind, CadHandle, jobs};
use std::cell::OnceCell;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[tokio::test]
async fn an_inline_handle_runs_jobs_on_its_fake() {
    let handle = CadHandle::inline(FakeCad::new());
    let made = handle
        .run(|cad| cad.new_document("Doc").map(|d| d.name))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(made, "Doc");
    // Clones share the same fake.
    let other = handle.clone();
    let names = other
        .run(|cad| cad.documents().unwrap().len())
        .await
        .unwrap();
    assert_eq!(names, 1);
}

#[tokio::test]
async fn a_panicking_job_is_a_failure_and_the_next_job_runs() {
    let handle = CadHandle::inline(FakeCad::new());
    let error = handle.run(|_| -> () { panic!("boom") }).await.unwrap_err();
    assert_eq!(error.kind, CadErrorKind::Failed);
    assert!(error.message.contains("boom"), "{error}");
    assert!(handle.run(|cad| cad.documents().is_ok()).await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queued_jobs_run_where_the_queue_is_drained() {
    let (handle, queue) = jobs::queue();
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let main = std::thread::spawn(move || {
        let mut cad = FakeCad::new();
        let mut ran = 0;
        while !stopping.load(Ordering::Acquire) {
            ran += queue
                .wait_and_drain(
                    &mut cad,
                    Duration::from_millis(10),
                    Duration::from_millis(20),
                )
                .expect("handles are alive");
        }
        ran
    });
    let thread = handle.run(|_| std::thread::current().id()).await.unwrap();
    assert_ne!(thread, std::thread::current().id());
    let name = handle
        .run(|cad| cad.new_document("Doc").unwrap().name)
        .await
        .unwrap();
    assert_eq!(name, "Doc");
    let error = handle.run(|_| -> () { panic!("boom") }).await.unwrap_err();
    assert!(error.message.contains("boom"), "{error}");
    let count = handle
        .run(|cad| cad.documents().unwrap().len())
        .await
        .unwrap();
    assert_eq!(count, 1, "the panic didn't lose the documents");
    stop.store(true, Ordering::Release);
    assert_eq!(main.join().unwrap(), 4);
}

#[tokio::test]
async fn a_job_nobody_picks_up_fails_as_busy_and_never_runs() {
    let (handle, queue) = queue_with(4, Duration::from_millis(50));
    let ran = Arc::new(AtomicBool::new(false));
    let flag = ran.clone();
    let error = handle
        .run(move |_| flag.store(true, Ordering::Release))
        .await
        .unwrap_err();
    assert_eq!(error.kind, CadErrorKind::Failed);
    assert!(error.message.contains("busy"), "{error}");
    let mut cad = FakeCad::new();
    assert_eq!(queue.drain(&mut cad, Duration::from_secs(1)), 0);
    assert!(!ran.load(Ordering::Acquire));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_job_picked_up_in_time_may_take_longer() {
    let (handle, queue) = queue_with(4, Duration::from_millis(100));
    let main = std::thread::spawn(move || {
        let mut cad = FakeCad::new();
        queue.wait_and_drain(&mut cad, Duration::from_secs(5), Duration::from_secs(1))
    });
    let answer = handle
        .run(|_| {
            std::thread::sleep(Duration::from_millis(300));
            42
        })
        .await
        .unwrap();
    assert_eq!(answer, 42);
    assert_eq!(main.join().unwrap(), Some(1));
}

#[tokio::test]
async fn a_full_queue_is_busy_at_once() {
    let (handle, _queue) = queue_with(1, Duration::from_secs(60));
    let waiting = handle.clone();
    let first = tokio::spawn(async move { waiting.run(|_| ()).await });
    // Lets the first call take the only place in the queue.
    tokio::time::sleep(Duration::from_millis(250)).await;
    let started = std::time::Instant::now();
    let error = handle.run(|_| ()).await.unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(error.message.contains("busy"), "{error}");
    first.abort();
}

#[tokio::test]
async fn draining_respects_its_budget_and_reports_closed_queues() {
    let (handle, queue) = queue_with(8, Duration::from_secs(60));
    let mut tasks = Vec::new();
    for _ in 0..3 {
        let handle = handle.clone();
        tasks.push(tokio::spawn(async move {
            handle
                .run(|_| std::thread::sleep(Duration::from_millis(30)))
                .await
        }));
    }
    // Lets the three tasks queue their jobs.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut cad = FakeCad::new();
    // A budget smaller than one job still runs one job.
    assert_eq!(queue.drain(&mut cad, Duration::from_millis(1)), 1);
    assert_eq!(queue.drain(&mut cad, Duration::from_secs(5)), 2);
    for task in tasks {
        task.await.unwrap().unwrap();
    }
    drop(handle);
    assert_eq!(
        queue.wait_and_drain(
            &mut cad,
            Duration::from_millis(10),
            Duration::from_millis(10)
        ),
        None
    );
}

/// How long the tests give tokio tasks to queue their jobs. Generous, so a slow or busy
/// machine doesn't make them flaky; nothing waits this long when things work.
const SETTLE: Duration = Duration::from_millis(300);

/// A job that never runs if its caller is gone, and a flag that says whether it ran.
fn spawn_flagged(
    handle: &CadHandle,
) -> (
    tokio::task::JoinHandle<Result<(), joinwright_cad::CadError>>,
    Arc<AtomicBool>,
) {
    let ran = Arc::new(AtomicBool::new(false));
    let flag = ran.clone();
    let handle = handle.clone();
    let task = tokio::spawn(async move {
        handle
            .run(move |_| flag.store(true, Ordering::Release))
            .await
    });
    (task, ran)
}

#[tokio::test]
async fn a_caller_that_goes_away_before_pickup_never_runs_its_job() {
    let (handle, queue) = queue_with(4, Duration::from_secs(60));
    let (task, ran) = spawn_flagged(&handle);
    tokio::time::sleep(SETTLE).await;
    task.abort();
    let _ = task.await;
    let mut cad = FakeCad::new();
    assert_eq!(queue.drain(&mut cad, Duration::from_secs(1)), 0);
    assert!(!ran.load(Ordering::Acquire));
}

#[tokio::test]
async fn draining_skips_an_abandoned_job_and_runs_the_live_one_behind_it() {
    let (handle, queue) = queue_with(4, Duration::from_secs(60));
    let (gone, ran) = spawn_flagged(&handle);
    tokio::time::sleep(SETTLE).await;
    let live = {
        let handle = handle.clone();
        tokio::spawn(async move { handle.run(|_| 5).await })
    };
    tokio::time::sleep(SETTLE).await;
    gone.abort();
    let _ = gone.await;
    let mut cad = FakeCad::new();
    // Even with no budget, the live job is the one that has to run.
    assert_eq!(queue.drain(&mut cad, Duration::ZERO), 1);
    assert_eq!(live.await.unwrap().unwrap(), 5);
    assert!(!ran.load(Ordering::Acquire));
}

#[tokio::test]
async fn waiting_and_draining_stops_when_the_budget_is_spent() {
    let (handle, queue) = queue_with(4, Duration::from_secs(60));
    let mut tasks = Vec::new();
    for _ in 0..2 {
        let handle = handle.clone();
        tasks.push(tokio::spawn(async move {
            handle
                .run(|_| std::thread::sleep(Duration::from_millis(20)))
                .await
        }));
    }
    tokio::time::sleep(SETTLE).await;
    let mut cad = FakeCad::new();
    assert_eq!(
        queue.wait_and_drain(&mut cad, Duration::from_secs(1), Duration::ZERO),
        Some(1)
    );
    assert_eq!(queue.drain(&mut cad, Duration::from_secs(5)), 1);
    for task in tasks {
        task.await.unwrap().unwrap();
    }
}

#[tokio::test]
async fn a_queue_full_of_jobs_nobody_picked_up_says_freecad_is_not_responding() {
    let (handle, _queue) = queue_with(1, Duration::from_millis(50));
    let first = handle.run(|_| ()).await.unwrap_err();
    assert!(first.message.contains("busy"), "{first}");
    let second = handle.run(|_| ()).await.unwrap_err();
    assert_eq!(second.kind, CadErrorKind::Failed);
    assert!(second.message.contains("not responding"), "{second}");
}

thread_local! {
    /// The queue, on the thread that drains it, so a job can try to drain it again
    /// the way a Qt timer firing inside a job would.
    static QUEUE: OnceCell<JobQueue> = const { OnceCell::new() };
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_drain_inside_a_job_runs_nothing_and_leaves_the_jobs_queued() {
    let (handle, queue) = queue_with(8, Duration::from_secs(60));
    let order = Arc::new(Mutex::new(Vec::new()));
    let (go, ready) = std::sync::mpsc::channel::<()>();
    let main = std::thread::spawn(move || {
        QUEUE.with(|cell| {
            let _ = cell.set(queue);
        });
        ready.recv().unwrap();
        let mut cad = FakeCad::new();
        QUEUE.with(|cell| cell.get().unwrap().drain(&mut cad, Duration::from_secs(5)))
    });
    let outer = {
        let (handle, order) = (handle.clone(), order.clone());
        tokio::spawn(async move {
            handle
                .run(move |cad| {
                    let nested =
                        QUEUE.with(|cell| cell.get().unwrap().drain(cad, Duration::from_secs(5)));
                    order.lock().unwrap().push("outer");
                    nested
                })
                .await
        })
    };
    tokio::time::sleep(SETTLE).await;
    let behind = {
        let (handle, order) = (handle.clone(), order.clone());
        tokio::spawn(async move {
            handle
                .run(move |_| order.lock().unwrap().push("behind"))
                .await
        })
    };
    tokio::time::sleep(SETTLE).await;
    go.send(()).unwrap();
    assert_eq!(
        outer.await.unwrap().unwrap(),
        0,
        "the nested drain ran nothing"
    );
    behind.await.unwrap().unwrap();
    assert_eq!(main.join().unwrap(), 2);
    assert_eq!(*order.lock().unwrap(), ["outer", "behind"]);
}
