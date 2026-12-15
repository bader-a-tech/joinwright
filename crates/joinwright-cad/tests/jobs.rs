//! Jobs sent from the server's threads to the thread that owns the `Cad`.

use joinwright_cad::fake::FakeCad;
use joinwright_cad::jobs::queue_with;
use joinwright_cad::{CadErrorKind, CadHandle, jobs};
use std::sync::Arc;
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
    tokio::time::sleep(Duration::from_millis(20)).await;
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
    tokio::time::sleep(Duration::from_millis(50)).await;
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
