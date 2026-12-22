# Async and concurrency

Safe Rust rules out data races. It does not rule out deadlocks, lost work, starvation or unbounded growth.

## Don't block the runtime

No `std::thread::sleep`, synchronous I/O or long computation on a runtime thread. Move it to `spawn_blocking` or a rayon pool, with a limit on how much can run at once.

```rust
use std::sync::Arc;
use tokio::sync::Semaphore;

#[derive(Debug, thiserror::Error)]
pub enum WorkError {
    #[error("shutting down")]
    Closed(#[from] tokio::sync::AcquireError),
    #[error("worker failed")]
    Worker(#[from] tokio::task::JoinError),
}

/// # Errors
/// Fails if the semaphore is closed or the worker panics.
pub async fn checksum(limit: Arc<Semaphore>, data: Vec<u8>) -> Result<u64, WorkError> {
    let permit = limit.acquire_owned().await?;
    let sum = tokio::task::spawn_blocking(move || {
        let _permit = permit; // held until the work ends, even if the caller gives up
        data.iter().map(|&b| u64::from(b)).sum()
    })
    .await?;
    Ok(sum)
}
```

## Don't hold a lock across `.await`

A `std::sync` guard held across `.await` can deadlock the runtime. Narrow the scope; use `tokio::sync::Mutex` only when the critical section truly has to await.

```rust
use std::sync::Mutex;

#[derive(Debug, Default)]
pub struct Totals {
    sum: Mutex<u64>,
}

impl Totals {
    /// # Panics
    /// If another holder of the lock panicked.
    pub async fn record(&self, n: u64) {
        let total = {
            let mut sum = self.sum.lock().expect("totals lock poisoned");
            *sum = sum.saturating_add(n);
            *sum
        }; // guard dropped here
        publish(total).await;
    }
}

async fn publish(_total: u64) {
    tokio::task::yield_now().await;
}
```

## Cancellation

A future can be dropped at any `.await`: by `select!`, `timeout`, a disconnected client or an aborted task. Ask of each one: if it stops here, what is left half-done?

- Cancel-safe in `select!` loops: `mpsc::Receiver::recv`, `TcpListener::accept`, `AsyncReadExt::read`.
- Not cancel-safe: `read_exact`, `read_to_end`, `write_all`, and your own multi-step functions that update state between awaits.
- Running work in the branch body prevents another `select!` branch from canceling it, but dropping or aborting the enclosing task still cancels it. Work that must finish needs independently supervised execution and, when necessary, durable state and retries.

```rust
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub async fn worker(mut jobs: mpsc::Receiver<u64>, shutdown: CancellationToken) -> u64 {
    let mut done = 0_u64;
    loop {
        tokio::select! {
            () = shutdown.cancelled() => break,
            job = jobs.recv() => {
                let Some(job) = job else { break };
                handle(job).await; // in the branch body, so shutdown cannot cut it short
                done = done.saturating_add(1);
            }
        }
    }
    done
}

async fn handle(_job: u64) {
    tokio::task::yield_now().await;
}
```

## Bound and supervise tasks

- Channels are bounded. `unbounded_channel` turns a slow consumer into memory exhaustion.
- Spawning per request is unbounded too: cap with a semaphore.
- Every external await has a timeout.
- Dropping a `JoinHandle` does **not** stop the task; dropping a `JoinSet` aborts its tasks. Keep handles and read their results, or panics vanish.

```rust
use tokio::task::JoinSet;
use tokio::time::{Duration, timeout};

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("fetch task failed")]
    Task(#[from] tokio::task::JoinError),
    #[error("fetch timed out")]
    Timeout(#[from] tokio::time::error::Elapsed),
}

/// Fetches every id, at most `parallel` at a time. The caller bounds `ids`.
///
/// # Errors
/// Fails when a completed task panics or times out; the rest are aborted.
pub async fn fetch_all(ids: Vec<u32>, parallel: usize) -> Result<Vec<u32>, FetchError> {
    let limit = parallel.max(1);
    let mut tasks = JoinSet::new();
    let mut results = Vec::new();
    for id in ids {
        if tasks.len() >= limit
            && let Some(joined) = tasks.join_next().await
        {
            results.push(joined??);
        }
        tasks.spawn(async move { timeout(Duration::from_secs(5), fetch(id)).await });
    }
    while let Some(joined) = tasks.join_next().await {
        results.push(joined??);
    }
    Ok(results)
}

async fn fetch(id: u32) -> u32 {
    tokio::task::yield_now().await;
    id
}
```

## Shutdown

Stop accepting, signal with a `CancellationToken`, wait for tracked tasks (`TaskTracker`) with a deadline, then exit. Say which work may be lost and make it safe to retry.

## Threads and locks

- Take multiple locks in one documented order.
- Don't call user code, callbacks or I/O while holding a lock.
- `std::thread::scope` borrows local data safely; rayon for data parallelism.
- Atomics: `Relaxed` for independent counters only. Publishing data needs `Release`/`Acquire`. Unsure: `SeqCst`, or a mutex.
- Test lock-free or hand-rolled synchronization with `loom` (`test/verification.md`).
