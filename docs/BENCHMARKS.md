# Benchmarks

Every number here was measured on the machine below. Raw per-trial data (JSON
+ CSV) is in `benchmarks/results/`. Every downloaded file was verified against
its expected SHA-256; a corrupt or failed run counts as a failure, never as a
time.

## Environment and method

| | |
|---|---|
| machine | cloud VM, Intel Xeon @ 2.30 GHz, **2 vCPU**, 8 GB RAM, Linux x86_64 |
| server | `velocity-bench-server` (separate process, same machine, loopback) |
| client | `velocity-bench` (release build); curl 8.5.0; GNU Wget 1.21.4 |
| trials | 10 per tool and profile (5 for 1 GiB loopback, 2 for 5 GiB), median / p95 / stddev reported |
| fairness | warm-up run per profile; tool order rotated every trial; fresh content seed per trial |

**Network shaping is simulated by the server, not by the OS.** Link capacity is
a token bucket shared by all connections of a profile (`pool_rate`); a
per-connection cap (`rate`) models servers that throttle each connection;
latency is a delay before response headers (time-to-first-byte). TCP itself
runs over loopback, so effects such as slow start over a real high-RTT path
are **not** reproduced. `tc netem` was not available in this environment.

**Not compared:** IDM, XDM, Motrix (Windows/desktop apps) and aria2 (could not
be downloaded here). Browsers were not compared. These comparisons must be
run on Windows — see ROADMAP.md.

Caveats: two profiles (100 Mbit/s and the per-connection profile) partially
overlapped with compilation/UI tests in the first run; both are bandwidth-
limited and their trial-to-trial stddev stayed ≤ 0.01 s. All loopback (CPU-
bound) runs and the A/B experiment ran with the machine otherwise idle.

## 1. Shared link is the bottleneck

`run-1797640676` (engine version before the adaptive tuning; the A/B section
re-measures adaptive on the final engine).

| profile | size | VELOCITY 1 conn | VELOCITY 8 conns | VELOCITY adaptive | curl |
|---|---|---|---|---|---|
| 10 Mbit/s, 80 ms | 5 MiB | 4.31 s | 4.31 s | 4.41 s | **4.23 s** |
| 100 Mbit/s, 40 ms | 50 MiB | 4.24 s | 4.24 s | 4.26 s | **4.19 s** |
| 500 Mbit/s, 20 ms | 200 MiB | 3.35 s | 3.36 s | 3.38 s | **3.33 s** |
| 1 Gbit/s, 10 ms | 400 MiB | 3.34 s | 3.34 s | 3.38 s | **3.32 s** |

Every tool saturates the link. VELOCITY is 0.6–4 % slower than curl here: it
spends one extra round trip on the range probe before data flows (largest on
the small, high-latency case). Extra connections give nothing when the link
is the bottleneck — the adaptive controller settles at 2–4 instead of 16.

## 2. Server caps each connection (where segmentation matters)

100 Mbit/s link, each connection capped at 12 Mbit/s, 25 MiB:

| tool | median | p95 | Mbit/s |
|---|---|---|---|
| curl (1 connection) | 17.48 s | 17.48 s | 12.0 |
| VELOCITY fixed 1 | 17.49 s | 17.50 s | 12.0 |
| VELOCITY fixed 2 | 8.76 s | 8.76 s | 23.9 |
| VELOCITY fixed 4 | 4.39 s | 4.39 s | 47.8 |
| **VELOCITY fixed 8** | **2.29 s** | 2.29 s | **91.5** |
| VELOCITY fixed 16 | 2.24 s | 2.25 s | 93.5 |
| VELOCITY adaptive (before tuning) | 5.44 s | 5.61 s | 38.6 |
| **VELOCITY adaptive (final)** | **3.37 s** | 3.43 s | **63.1** |

Fixed 8 connections are 7.6× faster than single-stream curl. The adaptive
mode does not yet match a well-chosen fixed count on short transfers: it has
to discover the right level (2 → 4 → 8) while the file is already downloading.

## 3. Optimization cycle: adaptive controller ramp

* **Baseline:** 1 s windows; one settle window after each change → a step
  costs ≥ 2 s; a 25 MiB transfer ends before reaching 8 connections.
* **Hypothesis:** shorter windows ramp faster; risk: noisier decisions,
  overshooting server connection limits.
* **Changes (final):** 250 ms windows; settle = max(window, 3 × TTFB) so
  high-latency links still get time for handshakes/slow start; a 429 wakes
  the controller immediately; 429s arriving while settling after a reduction
  are treated as one event (they are echoes of the same overshoot).

Results (10 trials each; `benchmarks/results/optimization-adaptive-window/`):

| scenario | 1000 ms window | 500 ms | 250 ms (final) |
|---|---|---|---|
| per-conn cap, 25 MiB | 5.59 s | 3.89 s (p95 5.09) | **3.37 s** (p95 3.43) |
| per-conn cap, 200 MiB (5 trials) | 20.32 s | 19.15 s | — |
| shared 100 Mbit/s link, 50 MiB | 4.26 s | — | 4.26 s |
| server 429s above 4 conns, 25 MiB | **5.59 s**, 0.1 rejections/run | 6.52 s, 2.6/run | 6.11 s, 2.4/run |

Intermediate finding: without the 429 debounce the 250 ms controller halved
repeatedly on a burst of 429s (8 → 4 → 2) and took **9.14 s** on the last row.

**Decision:** keep 250 ms. It is −40 % on per-connection-capped servers and
neutral on shared links. **Known regression:** +9 % (and ~2 rejected requests
per download) on servers that hard-limit concurrent connections; host
profiles mitigate this on repeat downloads by starting at the learned level.

Separate A/B of only the latency-scaled settle + immediate 429 reaction (with
1 s windows, previous vs new engine, same server): no time change; rejected
requests on the 4-connection server dropped from 2 to 0 per 10 runs; fixed
8 connections still produce 120 rejections per 10 runs (fixed mode retries by
design — use adaptive).

## 4. Unreliable connections

100 Mbit/s link, 20 % of response bodies cut mid-transfer, 5 % HTTP 500,
50 MiB:

| tool | failed runs | median | p95 |
|---|---|---|---|
| VELOCITY fixed 1 | **0/10** | 4.24 s | 4.59 s |
| VELOCITY fixed 8 | **0/10** | 4.26 s | 4.27 s |
| VELOCITY adaptive | **0/10** | 4.26 s | 5.00 s |
| curl (default options) | 2/10 | 4.19 s | 4.19 s |
| wget (`--tries=20`) | 1/10 | 4.19 s | 7.18 s |

VELOCITY resumes interrupted ranges instead of restarting. curl was run
without `--retry`; with retries it would restart from byte 0 since the
command has no `-C -`.

## 5. Engine overhead ceiling (no shaping, CPU-bound)

Client and server share the 2 vCPUs, so these are lower bounds.

| tool | 1 GiB median | Gbit/s | CPU s | 5 GiB median |
|---|---|---|---|---|
| VELOCITY fixed 1 | 1.00 s | 8.6 | 0.63 | — |
| VELOCITY fixed 4 | 0.98 s | 8.8 | 0.68 | — |
| VELOCITY fixed 8 | 1.10 s | 7.8 | 0.93 | 5.32 s |
| VELOCITY adaptive | 0.98 s | 8.7 | 0.71 | 5.05 s |
| curl | **0.88 s** | 9.8 | 0.66 | **4.89 s** |

Write-buffer experiment (fixed 8, 1 GiB): 64 KiB 1.05 s, **256 KiB 0.98–1.10 s
(default)**, 1 MiB 1.15 s — larger buffers were not faster; default kept.

## 6. Resources

* Bridge/core process while downloading 4 files at ~115 Mbit/s over 16
  connections: **3.2 % of one core, 18 MB resident** (debug build).
* Benchmark client process RSS after 1 GiB runs: 30 MB (1 conn) to 94 MB
  (8 conns, 256 KiB buffers). The 32 MiB in-flight write cap bounds memory.
* The UI stayed responsive with three concurrent downloads: screen switches
  took 47–75 ms (Playwright, headless Chrome).
* Memory of the Tauri app on Windows (WebView2) was **not measured**.

## Reproduce

See DEVELOPMENT.md → Benchmarks.
