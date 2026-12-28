//! Polite mode: ODM gives way to the user's other internet use.
//!
//! A full connection queues packets at the router or modem, so round-trip time rises. Like
//! LEDBAT (RFC 6817, behind BitTorrent's µTP), ODM keeps the queue it causes near a small
//! target: it measures the base delay of the idle line, reads how far the current delay sits
//! above it, and caps its own speed to hold that near `TARGET_MS`. Another app (or another
//! device on the same router) that starts using the line raises the delay, and ODM backs off.
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::SpeedLimiter;

/// Queuing delay ODM aims to cause, in milliseconds.
pub const TARGET_MS: f64 = 50.0;
/// ODM never caps itself below this, so downloads keep moving and the delay stays measurable.
pub const FLOOR_BPS: f64 = 32.0 * 1024.0;
/// Speed at which polite mode starts before it has learned anything.
const START_BPS: f64 = 1024.0 * 1024.0;
/// How fast the cap grows on an empty line, per second, as a share of itself.
const GAIN: f64 = 0.5;
/// Base delay is the minimum over this many buckets of `BUCKET_SECS` each (two minutes).
const BASE_BUCKETS: usize = 10;
const BUCKET_SECS: f64 = 12.0;
/// The current delay is the minimum of this many recent samples, which filters jitter.
const RECENT: usize = 3;
/// After a halving, wait this long before halving again: the queue needs time to drain.
const HALVE_GAP_SECS: f64 = 1.0;
/// How often a probe runs.
pub const PROBE_EVERY: Duration = Duration::from_millis(500);
/// A probe slower than this counts as this much delay.
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

/// The delay math, without any network or clock of its own, so tests can feed it traces.
#[derive(Debug, Clone)]
pub struct Controller {
    rate: f64,
    /// Minimum delay of each base bucket, newest last, with when that bucket started.
    base: VecDeque<(f64, f64)>,
    recent: VecDeque<f64>,
    last_t: Option<f64>,
    last_halve: f64,
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            rate: START_BPS,
            base: VecDeque::new(),
            recent: VecDeque::new(),
            last_t: None,
            last_halve: f64::NEG_INFINITY,
        }
    }
}

impl Controller {
    /// Feeds one delay sample taken at `t` seconds. `throughput` is what ODM actually
    /// downloaded per second lately; `ceiling` is the user's own limit (0 = none).
    /// Returns the new cap in bytes per second.
    pub fn sample(&mut self, t: f64, rtt_ms: f64, throughput: f64, ceiling: u64) -> u64 {
        let dt = self.last_t.map_or(0.0, |l| (t - l).clamp(0.0, 2.0));
        self.last_t = Some(t);

        match self.base.back_mut() {
            Some((start, min)) if t - *start < BUCKET_SECS => *min = min.min(rtt_ms),
            _ => {
                self.base.push_back((t, rtt_ms));
                if self.base.len() > BASE_BUCKETS {
                    self.base.pop_front();
                }
            }
        }
        self.recent.push_back(rtt_ms);
        if self.recent.len() > RECENT {
            self.recent.pop_front();
        }

        let base = self.base.iter().map(|b| b.1).fold(f64::INFINITY, f64::min);
        let now = self.recent.iter().copied().fold(f64::INFINITY, f64::min);
        let queue = (now - base).max(0.0);

        if queue > 2.0 * TARGET_MS {
            if t - self.last_halve >= HALVE_GAP_SECS {
                self.rate /= 2.0;
                self.last_halve = t;
            }
        } else {
            let off = (TARGET_MS - queue) / TARGET_MS; // 1 on an empty line, -1 at twice the target
            self.rate *= 1.0 + GAIN * off * dt;
            // Don't let the cap run far ahead of what ODM really uses (a slow server, too few
            // downloads), or a busy line would take many halvings to reach.
            if off > 0.0 {
                self.rate = self.rate.min((throughput * 2.0).max(4.0 * FLOOR_BPS));
            }
        }
        self.rate = self.rate.max(FLOOR_BPS);
        if ceiling > 0 {
            self.rate = self.rate.min(ceiling as f64);
        }
        self.rate as u64
    }
}

/// Times a TCP handshake to `addr`: one round trip through the user's line.
async fn probe(addr: SocketAddr) -> f64 {
    let start = Instant::now();
    match tokio::time::timeout(PROBE_TIMEOUT, tokio::net::TcpStream::connect(addr)).await {
        Ok(Ok(_)) => start.elapsed().as_secs_f64() * 1000.0,
        // A refused or failed connect says nothing about the queue; a timeout does.
        Ok(Err(_)) => f64::NAN,
        Err(_) => PROBE_TIMEOUT.as_secs_f64() * 1000.0,
    }
}

/// Well-known hosts that answer on 443 almost everywhere. The first that answers is used.
const PROBE_HOSTS: [&str; 3] = ["1.1.1.1:443", "8.8.8.8:443", "9.9.9.9:443"];

/// Runs polite mode for as long as the program does. `on` says whether it should act now
/// (the setting, read through its schedule); while it is off or nothing downloads, it
/// removes its cap and stays quiet.
pub async fn run(limiter: Arc<SpeedLimiter>, on: Arc<AtomicBool>) {
    let hosts: Vec<SocketAddr> = PROBE_HOSTS.iter().filter_map(|h| h.parse().ok()).collect();
    let mut host = 0usize;
    let mut ctl: Option<Controller> = None;
    let started = Instant::now();
    let mut last_taken = limiter.taken();
    let mut last_at = Instant::now();
    let mut throughput = 0.0f64;
    loop {
        tokio::time::sleep(PROBE_EVERY).await;
        let taken = limiter.taken();
        let secs = last_at.elapsed().as_secs_f64().max(0.001);
        let speed = taken.saturating_sub(last_taken) as f64 / secs;
        throughput = 0.7 * throughput + 0.3 * speed;
        last_taken = taken;
        last_at = Instant::now();

        if !on.load(Ordering::Relaxed) || speed == 0.0 {
            if ctl.take().is_some() || limiter.effective() != limiter.rate() {
                limiter.set_cap(0);
            }
            throughput = 0.0;
            continue;
        }
        let rtt = probe(hosts[host]).await;
        if rtt.is_nan() {
            host = (host + 1) % hosts.len();
            continue;
        }
        let c = ctl.get_or_insert_with(Controller::default);
        let cap = c.sample(
            started.elapsed().as_secs_f64(),
            rtt,
            throughput,
            limiter.rate(),
        );
        limiter.set_cap(cap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: f64 = 1024.0 * 1024.0;

    /// Feeds `secs` of samples every 0.5 s with the given delay, ODM using all it may.
    fn feed(c: &mut Controller, t: &mut f64, secs: f64, rtt: impl Fn(f64) -> f64) -> u64 {
        let mut cap = 0;
        let end = *t + secs;
        while *t < end {
            cap = c.sample(*t, rtt(*t), c.rate, 0);
            *t += 0.5;
        }
        cap
    }

    #[test]
    fn an_empty_line_lets_odm_speed_up() {
        let mut c = Controller::default();
        let mut t = 0.0;
        let cap = feed(&mut c, &mut t, 10.0, |_| 20.0);
        assert!(
            cap as f64 > 8.0 * MB,
            "cap {cap} should have grown well past the start"
        );
    }

    #[test]
    fn rising_delay_halves_the_cap_quickly() {
        let mut c = Controller::default();
        let mut t = 0.0;
        let before = feed(&mut c, &mut t, 10.0, |_| 20.0);
        // Someone else filled the line. The recent-minimum filter needs three samples (1 s) to
        // see it; by 2.5 s the cap has been halved twice.
        let after = feed(&mut c, &mut t, 2.5, |_| 140.0);
        assert!(after <= before / 2, "{before} -> {after}");
    }

    #[test]
    fn delay_near_the_target_holds_steady() {
        let mut c = Controller::default();
        let mut t = 0.0;
        feed(&mut c, &mut t, 5.0, |_| 20.0); // learn the base
        c.rate = 4.0 * MB;
        // Once the filter holds only on-target samples, the cap stops moving.
        let settled = feed(&mut c, &mut t, 1.5, |_| 20.0 + TARGET_MS) as f64;
        let cap = feed(&mut c, &mut t, 10.0, |_| 20.0 + TARGET_MS);
        let drift = (cap as f64 - settled).abs() / settled;
        assert!(drift < 0.05, "cap drifted {drift:.2}");
    }

    #[test]
    fn jitter_alone_does_not_slam_the_brakes() {
        let mut c = Controller::default();
        let mut t = 0.0;
        feed(&mut c, &mut t, 5.0, |_| 20.0);
        let before = c.rate;
        // ±15 ms of noise around the base, with a lone 90 ms spike filtered out by the minimum.
        let cap = feed(&mut c, &mut t, 10.0, |t| {
            if (t * 2.0) as i64 % 7 == 0 {
                90.0
            } else {
                20.0 + 15.0 * (t * 3.0).sin()
            }
        });
        assert!(cap as f64 >= before, "{before} -> {cap}");
    }

    #[test]
    fn never_below_the_floor_or_above_the_users_limit() {
        let mut c = Controller::default();
        let mut t = 0.0;
        feed(&mut c, &mut t, 2.0, |_| 20.0);
        let low = feed(&mut c, &mut t, 30.0, |_| 900.0);
        assert_eq!(low, FLOOR_BPS as u64);
        let mut c = Controller::default();
        for i in 0..40 {
            let cap = c.sample(i as f64 * 0.5, 20.0, 100.0 * MB, 2_000_000);
            assert!(cap <= 2_000_000);
        }
    }

    #[test]
    fn the_base_follows_a_route_change_up() {
        let mut c = Controller::default();
        let mut t = 0.0;
        feed(&mut c, &mut t, 10.0, |_| 20.0);
        // The line now idles at 80 ms. At first that reads as a queue; after the base window
        // rolls over (2 minutes) ODM runs freely again.
        feed(&mut c, &mut t, 130.0, |_| 80.0);
        let low = c.rate;
        let cap = feed(&mut c, &mut t, 10.0, |_| 80.0);
        assert!(cap as f64 > low * 2.0, "{low} -> {cap}");
    }

    #[test]
    fn the_cap_stays_near_what_odm_really_uses() {
        let mut c = Controller::default();
        for i in 0..60 {
            let cap = c.sample(i as f64 * 0.5, 20.0, 300.0 * 1024.0, 0);
            assert!(cap as f64 <= 600.0 * 1024.0 + 1.0, "cap {cap} at {i}");
        }
    }
}
