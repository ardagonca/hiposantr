//! Background analysis. A result is only ever returned for the key it was computed from.
use eframe::egui;
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

const QUIET: Duration = Duration::from_millis(200);

/// Work that gets a cancellation check and returns None when cancelled.
pub type Job<R> = Box<dyn FnOnce(&dyn Fn() -> bool) -> Option<R> + Send>;

pub struct Worker<K, R> {
    jobs: mpsc::Sender<(u64, Job<R>)>,
    results: mpsc::Receiver<(u64, R)>,
    latest: Arc<AtomicU64>,
    /// Newest key, since when it has been wanted, and whether its job was sent.
    wanted: Option<(K, Instant, bool)>,
    ready: Option<(K, R)>,
}

impl<K: PartialEq + Clone, R: Send + 'static> Worker<K, R> {
    pub fn new(ctx: &egui::Context) -> Self {
        let (jobs, queue) = mpsc::channel::<(u64, Job<R>)>();
        let (sender, results) = mpsc::channel();
        let latest = Arc::new(AtomicU64::new(0));
        let (newest, ctx) = (latest.clone(), ctx.clone());
        thread::spawn(move || {
            for (id, job) in queue {
                let result = job(&|| newest.load(Ordering::Relaxed) != id);
                if result.is_some_and(|result| sender.send((id, result)).is_err()) {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            jobs,
            results,
            latest,
            wanted: None,
            ready: None,
        }
    }

    /// Result for exactly this key, or None while it is being computed. A changed key cancels
    /// the running job; the new one starts once the key has been stable for a moment.
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        key: &K,
        make: impl FnOnce() -> Job<R>,
    ) -> Option<&R> {
        while let Ok((id, result)) = self.results.try_recv() {
            if id == self.latest.load(Ordering::Relaxed) {
                if let Some((key, ..)) = &self.wanted {
                    self.ready = Some((key.clone(), result));
                }
            }
        }
        if self.ready.as_ref().is_none_or(|(ready, _)| ready != key) {
            if self
                .wanted
                .as_ref()
                .is_none_or(|(wanted, ..)| wanted != key)
            {
                self.latest.fetch_add(1, Ordering::Relaxed);
                self.wanted = Some((key.clone(), Instant::now(), false));
            }
            if let Some((_, since, sent @ false)) = &mut self.wanted {
                match QUIET.checked_sub(since.elapsed()) {
                    Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
                    _ => {
                        *sent = true;
                        let _ = self
                            .jobs
                            .send((self.latest.load(Ordering::Relaxed), make()));
                    }
                }
            }
        }
        self.ready
            .as_ref()
            .filter(|(ready, _)| ready == key)
            .map(|(_, result)| result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_key_wins_and_old_results_never_show() {
        let ctx = egui::Context::default();
        let mut worker: Worker<u32, u32> = Worker::new(&ctx);
        let wait = |worker: &mut Worker<u32, u32>, key: u32| {
            let start = Instant::now();
            loop {
                let slow: Job<u32> = Box::new(move |cancelled| {
                    for _ in 0..20 {
                        if cancelled() {
                            return None;
                        }
                        thread::sleep(Duration::from_millis(5));
                    }
                    Some(key * 10)
                });
                if let Some(result) = worker.get(&ctx, &key, || slow) {
                    return (*result, start.elapsed());
                }
                assert!(start.elapsed() < Duration::from_secs(10));
                thread::sleep(Duration::from_millis(2));
            }
        };
        let (first, elapsed) = wait(&mut worker, 1);
        assert_eq!(first, 10);
        assert!(elapsed >= QUIET);
        // Rapid changes are merged: none of these jobs may start.
        for key in 2..50 {
            assert!(worker
                .get(&ctx, &key, || panic!("started without a pause"))
                .is_none());
        }
        // Start 50, then leave it for 51 while it runs.
        assert!(worker.get(&ctx, &50, || unreachable!()).is_none());
        thread::sleep(QUIET);
        let job = || -> Job<u32> {
            Box::new(|cancelled| {
                while !cancelled() {
                    thread::sleep(Duration::from_millis(1));
                }
                None
            })
        };
        assert!(worker.get(&ctx, &50, job).is_none());
        assert_eq!(wait(&mut worker, 51).0, 510);
        // The finished key answers at once; a different key does not get its result.
        assert_eq!(worker.get(&ctx, &51, || unreachable!()), Some(&510));
        assert_eq!(worker.get(&ctx, &1, || unreachable!()), None);
    }
}
