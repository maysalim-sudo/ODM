//! Token bucket that allows debt, so a request larger than the bucket
//! waits proportionally instead of spinning forever.
//!
//! Two limits feed it: the user's `rate` and polite mode's `cap`. The lower non-zero one
//! applies; 0 means "no limit" for either.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Bucket {
    rate: u64,
    cap: u64,
    tokens: f64,
    last: Instant,
}

impl Bucket {
    fn effective(&self) -> u64 {
        lower_limit(self.rate, self.cap)
    }

    fn reset(&mut self) {
        self.tokens = self.effective() as f64;
        self.last = Instant::now();
    }
}

/// The lower of two limits where 0 means none.
fn lower_limit(a: u64, b: u64) -> u64 {
    match (a, b) {
        (0, x) | (x, 0) => x,
        (a, b) => a.min(b),
    }
}

pub struct SpeedLimiter {
    inner: Mutex<Bucket>,
    changed: tokio::sync::Notify,
    /// Bytes that went through `acquire`, for polite mode's throughput reading.
    taken: AtomicU64,
}

impl SpeedLimiter {
    pub fn new(rate_bps: u64) -> Self {
        Self {
            inner: Mutex::new(Bucket {
                rate: rate_bps,
                cap: 0,
                tokens: rate_bps as f64,
                last: Instant::now(),
            }),
            changed: tokio::sync::Notify::new(),
            taken: AtomicU64::new(0),
        }
    }

    /// The user's limit (not polite mode's cap).
    pub fn rate(&self) -> u64 {
        self.inner.lock().unwrap().rate
    }

    /// The limit in force: the lower of the user's limit and polite mode's cap.
    pub fn effective(&self) -> u64 {
        self.inner.lock().unwrap().effective()
    }

    pub fn set_rate(&self, bps: u64) {
        {
            let mut b = self.inner.lock().unwrap();
            b.rate = bps;
            b.reset();
        }
        // Anyone sleeping off debt under the old rate re-evaluates now.
        self.changed.notify_waiters();
    }

    /// Polite mode's cap; 0 removes it.
    pub fn set_cap(&self, bps: u64) {
        {
            let mut b = self.inner.lock().unwrap();
            if b.cap == bps {
                return;
            }
            let before = b.effective();
            b.cap = bps;
            if b.effective() == before {
                return;
            }
            // Keep the tokens already earned, up to one second at the new rate, so frequent
            // small adjustments don't hand out a fresh full bucket each time.
            let e = b.effective() as f64;
            if e > 0.0 {
                b.tokens = b.tokens.min(e);
            }
        }
        self.changed.notify_waiters();
    }

    /// All bytes that went through `acquire` so far.
    pub fn taken(&self) -> u64 {
        self.taken.load(Ordering::Relaxed)
    }

    pub async fn acquire(&self, n: usize) {
        self.taken.fetch_add(n as u64, Ordering::Relaxed);
        // Created before the wait is computed, so a set_rate in between is not missed.
        let changed = self.changed.notified();
        tokio::pin!(changed);
        let wait = {
            let mut b = self.inner.lock().unwrap();
            let rate = b.effective();
            if rate == 0 {
                return;
            }
            let now = Instant::now();
            let rate = rate as f64;
            b.tokens = (b.tokens + now.duration_since(b.last).as_secs_f64() * rate).min(rate);
            b.last = now;
            b.tokens -= n as f64;
            if b.tokens < 0.0 {
                Duration::from_secs_f64(-b.tokens / rate)
            } else {
                Duration::ZERO
            }
        }; // lock released before sleeping
        if !wait.is_zero() {
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = &mut changed => {} // rate changed: old debt is re-evaluated
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lower_limit_applies() {
        assert_eq!(lower_limit(0, 0), 0);
        assert_eq!(lower_limit(0, 500), 500);
        assert_eq!(lower_limit(800, 0), 800);
        assert_eq!(lower_limit(800, 500), 500);
        assert_eq!(lower_limit(300, 500), 300);
    }

    #[test]
    fn cap_lowers_but_rate_reports_the_users_limit() {
        let l = SpeedLimiter::new(1000);
        l.set_cap(400);
        assert_eq!(l.rate(), 1000);
        assert_eq!(l.effective(), 400);
        l.set_cap(0);
        assert_eq!(l.effective(), 1000);
        l.set_rate(0);
        l.set_cap(700);
        assert_eq!(l.effective(), 700);
    }

    #[tokio::test]
    async fn counts_bytes_taken() {
        let l = SpeedLimiter::new(0);
        l.acquire(100).await;
        l.acquire(50).await;
        assert_eq!(l.taken(), 150);
    }
}
