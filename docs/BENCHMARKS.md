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

**Sections 1–6 are the phase-1 baseline** (VELOCITY vs curl/wget, engine in
the benchmark process). **Sections 7–9 are phase 2**: every tool, VELOCITY
included, runs as a separate process (`velocity-dl`), CPU time and peak RSS
come from `wait4`, and aria2 1.37.0 and headless Chrome (Playwright, real
browser download manager) are compared. See §8 for what was *not* compared.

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

## 7. Phase 2 engine changes: before/after (A/B)

Baseline = commit `06d4db7`, after = `7c31adf`, run interleaved (A, B, A, B …)
against the same server, 10 trials each. Raw data:
`benchmarks/results/phase2-ab-*`.

| profile | tool | before median s | after median s | change | before p95 | after p95 |
|---|---|---|---|---|---|---|
| 1 MiB, 30 ms TTFB | adaptive | 0.106 | 0.074 | **−29 %** | 0.107 | 0.080 |
| 1 MiB, 30 ms TTFB | fixed-8 | 0.106 | 0.073 | **−31 %** | 0.109 | 0.074 |
| 50 MiB, 100 Mbit/s, 40 ms | adaptive | 4.264 | 4.219 | −1.1 % | 4.284 | 4.245 |
| 25 MiB, 30 Mbit/s, 200 ms | adaptive | 7.476 | 7.379 | −1.3 % | 7.477 | 7.528 |
| 12 Mbit/s per connection | adaptive | 3.328 | 3.018 | −9.3 % | 3.391 | 3.060 |
| 429 above 4 connections | adaptive | 6.047 | 5.795 | −4.2 % | 8.613 | 8.175 |
| 429 above 4 connections | fixed-8 | 5.528 | 4.723 | −14.6 % | 5.587 | 4.797 |
| 20 % cuts + 5 % 500s | adaptive | 4.272 | 4.234 | −0.9 % | 4.522 | 4.298 |
| 1 GiB, 1 Gbit/s | adaptive | 8.602 | 8.579 | −0.3 % | 8.687 | 8.585 |

No profile got slower; CPU time per download was unchanged (±0.01 s).
What changed:

* **Probe reuse** — the inspection request is `bytes=0-` and its body becomes
  the first worker's stream: one round trip fewer before data flows (the
  1 MiB rows). Tests prove a fixed-1 download now makes exactly one request.
* **Rate-aware splitting** — a range is split even below `min_segment` (down
  to 256 KiB pieces) when its second half would still take ≥ 4 TTFB at the
  measured per-connection rate. Shortens the tail on throttled servers
  (per-connection-capped and 429 rows).
* **Wall-clock controller ceilings** (15 s after a useless step up, 60 s
  after 429/503, re-probe every 10 s): with 250 ms windows, window-counted
  ceilings re-tested a connection-limited server four times as often.
* **429 right after a step up returns to the previous level** instead of
  halving. Before: "limit 4, probed 5" → 2 connections for a minute (the
  8.2–8.6 s p95 above). After the change, the same profile measured
  separately (12 interleaved trials each): median 5.86 → 5.58 s, worst
  8.17 → 5.81 s.
* **Checkpoint every 250 ms instead of 1 s** — see §9.

**Slow-line measurement fix** (found by the second Windows run: on a ~4
Mbit/s line the controller logged "0.0 Mbit/s" and climbed blindly to 16
connections). Rates now use received bytes and windows need ≥ 1 MiB (max 4 s).
Median of 3, previous build vs fixed build: 60 KB/s per connection 31.2 →
**18.6 s** (previous build varied 21.9–31.2 s); 4 Mbit/s shared line 17.5 →
17.2 s (line limit 16.8 s); 100 Mbit/s 4.20 → 4.19 s; 12 Mbit/s per connection
3.05 → 3.02 s. A 256 KiB minimum was also tried: 21.3 s on the slow profile,
so 1 MiB was kept.

Tried and **reverted** because it measured worse: not lowering the target when
little work is left (429 profile 5.40 → 5.72 s median).

## 8. Competitive lab (phase 2)

Run `benchmarks/results/phase2-competitive` (commit `7c31adf`, 2 vCPU Xeon @ 2.10 GHz
VM, idle). aria2 1.37.0 with `-x16 -s16 -k1M` and with one connection; curl
8.5.0; Chrome for Testing 158 headless via Playwright, timed from click to completed
download. Every file was SHA-256 checked. Medians in seconds (p95 in the raw
data); **bold** = fastest within 2 %.

| scenario | VELOCITY adaptive | VELOCITY fixed-8 | aria2 x16 | aria2 x1 | curl | Chrome |
|---|---|---|---|---|---|---|
| 1 MiB, 100 Mbit/s, 30 ms | **0.07** | **0.07** | 0.09 | 0.09 | 0.08 | 0.10 |
| 50 MiB home line 100 Mbit/s | **4.22** | 4.25 | 4.25 | 4.24 | **4.20** | 4.24 |
| 25 MiB, 30 Mbit/s, 200 ms TTFB | 7.31 | 7.38 | 7.29 | **7.18** | **7.15** | **7.19** |
| 12 Mbit/s per connection | 3.06 | 2.30 | **2.18** | 17.50 | 17.47 | 17.50 |
| server without ranges | **4.21** | **4.21** | 4.31 | 4.23 | **4.19** | 4.24 |
| 429 above 4 connections | 5.78 | **4.77** | 4.92 | 17.50 | 17.47 | – |
| 20 % cuts + 5 % 500s | **4.23** | 4.27 | 4.27 | 4.24 | **4.20** (1/6 failed) | 4.24 |
| killed after 2 s, resumed | 5.25 → **4.50**¹ | 5.35 → 4.51¹ | 6.33 | 6.24 | **4.19** | – |
| 4 simultaneous, shared 100 Mbit/s | 9.39 | **8.76** | **8.71** | 17.81 | 17.71 | – |
| 1 GiB, 1 Gbit/s | **8.58** | **8.59** | 8.95 | 8.91 | **8.57** | 8.89 |

¹ after the 250 ms checkpoint change (§9); the competitive run used 1 s.

| resources (median per download) | VELOCITY | aria2 x16 | curl |
|---|---|---|---|
| peak RSS, 50 MiB at 100 Mbit/s | 9–11 MB | 31 MB | 10 MB |
| peak RSS, 1 GiB at 1 Gbit/s | 21–22 MB | 31 MB | 10 MB |
| CPU, 1 GiB | 1.45–1.51 s | 1.57 s | 1.21 s |
| re-downloaded bytes on resume | 1.06× (was 1.24×) | 1.48× | 1.00× |

What this shows, honestly:

* **When the link is the bottleneck, every tool is within ~1–2 %.** Extra
  connections cannot beat a full pipe; VELOCITY matches curl there.
* **Where servers throttle per connection, segmentation wins by 5–8×**
  (VELOCITY, aria2) over single-connection tools (curl, Chrome, aria2 x1).
* **VELOCITY's adaptive mode is still 30–40 % slower than aria2 x16 / fixed-8
  on per-connection-capped servers** (3.06 vs 2.18 s): it starts at 2
  connections and climbs as measurements justify it, while aria2 opens 16
  at once. That is the cost of not hammering servers that do not need it;
  it is the main remaining gap.
* **On a server that answers 429 above 4 connections, VELOCITY adaptive
  (5.78 s) is 18 % slower than aria2 x16 (4.92 s)**, which retries silently
  and kept 4 working connections. VELOCITY sends far fewer rejected requests
  than its own fixed-8 mode (12 vs 72 retries).
* **Resume**: curl `-C -` re-sends nothing because it trusts the file size;
  VELOCITY only trusts bytes covered by an fsync'ed checkpoint (safer after a
  power loss), which costs 6 % extra transfer with 250 ms checkpoints.
  aria2 re-downloaded 48 % with its default control-file save interval.
* **Memory**: VELOCITY's engine process uses about a third of aria2 x16's RSS.
* **Reliability**: no VELOCITY failure in any phase-2 run; curl failed 1 of 6
  runs on the unstable profile (it does not retry by default).

**Not compared, and why:** IDM, XDM and Motrix are Windows/desktop GUI
applications without an unattended command-line mode suitable for timed,
repeated trials, and none was installed on the test machines; Microsoft Edge
was not available in the Linux lab. No numbers for them are claimed. The
Windows validation script detects them and benchmarks curl/aria2 against a
public file on the user's real connection.

## 9. Checkpoint interval

Killed after 2 s at 100 Mbit/s, resumed (6 trials): checkpoint every 1 s →
1.24× bytes transferred, 5.25 s; every 250 ms → **1.06×, 4.50 s**. 1 GiB at
1 Gbit/s and 512 MiB unthrottled, 5 alternating trials each: 8.59 vs 8.57 s
and 0.74 vs 0.69 s — no measurable cost on this disk. (fsync cost on NTFS has
not been measured separately.)

## Reproduce

See DEVELOPMENT.md → Benchmarks.
