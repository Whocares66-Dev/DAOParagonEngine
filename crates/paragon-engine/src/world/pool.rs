//! Threads of the load's own, for the pictures an area is made of (issue #93): the files read, decoded, converted and
//! baked while the main thread goes on with the models and the figures. Bevy's task pools are not used: a system that
//! waits for its work on the compute pool's thread, with that pool's one thread (a small machine), would wait for ever,
//! and the async pool's four threads are too few for what a camp asks.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Mutex, OnceLock};

type Job = Box<dyn FnOnce() + Send>;

struct Pool {
    jobs: Sender<Job>,
}

fn pool() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| {
        let (jobs, queue) = channel::<Job>();
        let queue = std::sync::Arc::new(Mutex::new(queue));
        let threads = std::thread::available_parallelism()
            .map_or(4, std::num::NonZero::get)
            .clamp(2, 32);
        for n in 0..threads {
            let queue = queue.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("paragon load {n}"))
                .spawn(move || {
                    loop {
                        let job = match queue.lock() {
                            Ok(queue) => queue.recv(),
                            Err(_) => return,
                        };
                        match job {
                            // A job that panics ends itself (its asker finds no answer); the thread goes on.
                            Ok(job) => _ = catch_unwind(AssertUnwindSafe(job)),
                            Err(_) => return,
                        }
                    }
                });
            if spawned.is_err() {
                break;
            }
        }
        Pool { jobs }
    })
}

/// Non-blocking poll result for a background pool job.
#[derive(Debug, PartialEq, Eq)]
pub enum Poll<T> {
    Ready(T),
    Pending,
    Disconnected,
}

/// A job's answer to come.
///
/// Wrapping the single-consumer `Receiver` in a `Mutex` makes `Waiting<T>: Sync` (required by Bevy
/// `Resource`s) while `wait(self)` (`into_inner`) and `try_take(&mut self)` (`get_mut`) avoid any
/// runtime lock acquisition.
pub struct Waiting<T>(Mutex<Receiver<T>>);

impl<T> Waiting<T> {
    /// Waits for the answer; none if the job panicked.
    pub fn wait(self) -> Option<T> {
        self.0.into_inner().ok()?.recv().ok()
    }

    /// Non-blocking check for whether the job has finished.
    pub fn try_take(&mut self) -> Poll<T> {
        let Ok(rx) = self.0.get_mut() else {
            return Poll::Disconnected;
        };
        match rx.try_recv() {
            Ok(value) => Poll::Ready(value),
            Err(TryRecvError::Empty) => Poll::Pending,
            Err(TryRecvError::Disconnected) => Poll::Disconnected,
        }
    }
}

/// Runs `work` on one of the pool's threads.
pub fn spawn<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Waiting<T> {
    let (answer, waiting) = channel();
    let job: Job = Box::new(move || {
        let _ = answer.send(work());
    });
    // With no thread to take it (none could be made), it is run here.
    if let Err(failed) = pool().jobs.send(job) {
        (failed.0)();
    }
    Waiting(Mutex::new(waiting))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_comes_back_in_order_asked_and_a_panic_is_only_its_own() {
        let squares: Vec<_> = (0..100u64).map(|n| spawn(move || n * n)).collect();
        for (n, square) in squares.into_iter().enumerate() {
            assert_eq!(square.wait(), Some((n * n) as u64));
        }
        let failed = spawn(|| -> u32 { panic!("a job that fails") });
        assert_eq!(failed.wait(), None);
        assert_eq!(spawn(|| 7).wait(), Some(7));
    }
}
