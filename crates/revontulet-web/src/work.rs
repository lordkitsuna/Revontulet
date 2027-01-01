//! `in_turn`: work that takes long, away from the threads that answer.

use std::sync::Arc;

use tokio::sync::Semaphore;
use tokio::task;

/// Runs it on a thread of its own once it is its turn. If nobody waits for it any more, it goes on
/// and keeps its turn, so that there are never more at once.
pub(crate) async fn in_turn<T: Send + 'static>(
    turns: &Arc<Semaphore>,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let turn = Arc::clone(turns).acquire_owned().await;
    let turn = turn.map_err(|error| error.to_string())?;
    let done = task::spawn_blocking(move || {
        let result = work();
        drop(turn);
        result
    });
    done.await
        .unwrap_or_else(|_| Err("something went wrong inside of Revontulet".to_owned()))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use std::thread;
    use std::time::Duration;

    use tokio::runtime::Runtime;
    use tokio::time;

    use super::*;

    /// As somebody does who hangs up at once, again and again.
    #[test]
    fn who_leaves_does_not_free_a_turn() {
        let runtime = Runtime::new().expect("it starts");
        let turns = Arc::new(Semaphore::new(1));
        let started = Arc::new(AtomicUsize::new(0));
        runtime.block_on(async {
            for _ in 0..5 {
                let started = Arc::clone(&started);
                let work = in_turn(&turns, move || {
                    started.fetch_add(1, Ordering::SeqCst);
                    thread::sleep(Duration::from_millis(200));
                    Ok(())
                });
                let left = time::timeout(Duration::from_millis(20), work).await;
                assert!(left.is_err(), "nobody waited for it");
            }
        });
        assert_eq!(started.load(Ordering::SeqCst), 1, "the others never began");
    }
}
