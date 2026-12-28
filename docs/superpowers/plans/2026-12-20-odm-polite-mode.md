# ODM Polite Mode: give way to the user's other internet use

**Goal:** a speed-menu option, "Polite: give way to my other apps". When it's on, ODM uses only the bandwidth nobody else needs. When a video call, game, stream or web page needs the connection, ODM slows down within about 1–2 seconds. When the connection is free again, ODM speeds back up.

**Status:** phase 1 built (delay controller, Settings switch, tray item, schedule). Not built yet: torrent support (1b) and adapter byte counters (phase 2). Name chosen: "Polite mode".

## How it works

ODM can't slow down other programs. It can only slow itself down. A small **controller** runs while any download is active. Several times a second it changes the rate of the global `SpeedLimiter` (`crates/odm-engine/src/limiter.rs`, using `set_rate`, which already wakes any waiting tasks). The download engine itself doesn't change.

The controller uses two signals:

1. **Delay (main signal, phase 1).** This follows LEDBAT (RFC 6817), the method BitTorrent's µTP and Windows background transfers use. A full connection queues packets in the router or modem, so round-trip time (RTT) goes up.
   - **Probe:** every 250 ms, time a TCP connect to a fixed target. Use the user's default gateway if it answers, otherwise a stable public host such as `1.1.1.1:443`. Don't use ICMP ping: it needs extra privileges on Linux. Keep the last few samples and use their minimum to filter out noise.
   - **Base delay:** the minimum RTT over a rolling 2-minute window, kept as ten 12-second buckets like LEDBAT does. This lets the baseline follow route changes.
   - **Queuing delay** = current RTT − base delay. The target is **50 ms** (fixed for v1; a setting can come later).
   - **Rate update (AIMD):**
     - Below the target: grow the rate in proportion to the remaining room, `rate += gain × (target − qdelay)/target × rate × dt`. Cap it at the user's own speed limit, if one is set.
     - Above the target: back off in proportion to the excess. Above 2× the target: cut the rate in half right away.
     - Never go below a floor of 32 KB/s, so downloads keep moving and the probe still has data to measure.
   - The gateway probe sees congestion from **other devices too**, such as a phone streaming on the same Wi-Fi.

2. **Adapter byte counters (phase 2, refinement).** The OS reports total bytes through the network adapter: Windows `GetIfEntry2` / `GetIfTable2`, Linux `/proc/net/dev`, using the adapter that carries the default route.
   - Other traffic = total adapter received − ODM's own received bytes (ODM already counts these for its speed display).
   - Line capacity = the highest total received rate seen over the last 24 h, saved between runs.
   - Ceiling = capacity − other traffic − 10 % reserve. The controller's rate is `min(ceiling, delay-based rate)`. This catches large competing downloads (Steam, OneDrive) before the delay even rises.

## Where the code goes

| Piece | Location |
|---|---|
| `PoliteController`: pure math, fed RTT samples and a clock, returns a rate. Unit-tested with synthetic RTT traces | new `crates/odm-engine/src/polite.rs` |
| RTT prober (tokio task, TCP connect timing, gateway discovery) | new `crates/odm-engine/src/polite/probe.rs` |
| Loop that ticks the controller and calls `limiter.set_rate`; starts when the first download starts, stops when the queue is idle | the engine manager next to `env.limiter` |
| Adapter counters (phase 2) | new `crates/odm-appcore/src/netstat.rs`, `#[cfg]` per OS |
| Setting `polite_mode: bool` (default off), saved with the other settings | `crates/odm-appcore/src/settings.rs` |
| Tray item "Polite: give way to my other apps" (a check item above the presets) | `app/src-tauri/src/speed_menu.rs` |
| Settings page toggle in the Speed section, plus a "Polite" tag on the status bar speed while it's slowing ODM down | `SettingsPage.svelte`, `StatusBar.svelte`, `SpeedChip.svelte` |

**Interaction with the fixed limit:** the user's fixed global limit stays the upper bound. Polite mode only ever goes lower. Per-download limits (local limiters) still apply as they do today.

**Torrents:** rqbit uses its own `LimitsConfig`. Phase 1 covers HTTP and HLS downloads. Phase 1b passes the controller's rate to rqbit's live rate limits, if its API allows changing them at runtime; check this first. Without that, a torrent would keep filling the connection and polite mode would just slow the HTTP downloads to nothing. Until then, the UI says "Polite mode doesn't apply to torrents yet".

## Steps

1. `PoliteController` with tests (TDD): steady base gives full speed; RTT goes up 100 ms → rate halves within one tick; noisy jitter ±15 ms → rate stays within ±20 %; route change (base moves up) → recovers after the window rolls over; floor and user cap are respected.
2. RTT prober: gateway discovery on Windows and Linux, fallback host, handling timeouts (a timeout counts as high delay, not as zero).
3. Connect the controller loop to the global limiter in the engine. Add an `odm-testserver` integration test with a simulated slow link and injected delay.
4. Setting + tray check item + Settings toggle + status chip tag.
5. Torrent support (1b): check rqbit's live rate limits and connect them, or show the notice.
6. Phase 2: adapter counters and capacity memory, then `min()` with the delay rate.
7. Manual check on real lines: start a large download, then a video call or YouTube at 1080p. Expected: the stream doesn't buffer, the call's ping stays within about 50 ms of idle, and ODM gets back above 80 % of the line within about 10 s after the other traffic stops.

## Risks and what to accept

- **Some speed lost:** ODM gives up about 5–15 % of the line to keep the queue short. That's the trade-off, and the reason the mode is off by default.
- **Noisy connections** (poor Wi-Fi, LTE): RTT jitter can make the rate bounce. Mitigations: minimum filtering, a slower gain, and a wider target (maybe 100 ms) if jitter stays high.
- **Bufferbloat elsewhere:** if the bottleneck is upstream of the gateway, the public fallback host still sees it. The gateway probe doesn't, so measure both and use the larger delay.
- **VPNs:** adapter counters count traffic twice (tunnel + physical adapter). In phase 2, skip counting when a tunnel adapter carries the default route, and rely on delay only.
- **Many connections:** ODM opens many connections per file, so they all share one global limiter. This is already the case today.

## Open questions for the user

- Name in the UI: "Polite mode", "Background mode", or "Give way to other apps"?
- Should it also be an option in the schedule ("polite during the day, full speed at night")?
