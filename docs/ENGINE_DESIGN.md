# Transfer engine design

Source: `crates/velocity-engine`.

## 1. Inspection

`HEAD` is unreliable in the wild, so the engine probes with
`GET` + `Range: bytes=0-0` and `Accept-Encoding: identity`:

| response | meaning |
|---|---|
| `206` + `Content-Range: bytes 0-0/N` | ranges supported, length N |
| `200` | server ignored the range → single stream; length from `Content-Length` (may be unknown) |
| `416` | usually an empty file → retried without a range |

Redirects are followed by reqwest with a custom policy that re-runs the
network policy on every hop. The final URL, ETag, Last-Modified, Content-Type
and a filename (Content-Disposition → URL path, sanitized) are recorded.

**Probe reuse (since phase 2).** The engine actually probes with
`bytes=0-` (`inspect_open`) and keeps the response open: the worker that
claims the range starting at byte 0 streams that body instead of making a new
request, so data flows on the first round trip (like curl). Servers that
answer `bytes=0-` with a full `200` but advertise `Accept-Ranges: bytes` get
one extra `bytes=0-0` probe so parallel downloading is not lost. A resumed
download whose byte 0 is already on disk drops the open response. The
request's extra headers (cookies/referer from an extractor) are sent on the
probe too. `inspect()` (used by the UI's "inspect URL") still uses
`bytes=0-0`.

## 2. Work pool and dynamic segmentation

`WorkPool` holds *pending* ranges (initially the gaps not yet on disk) and
one *active* range per worker (`pos`, `end`).

* A worker claims a pending range if one exists.
* Otherwise it **steals**: it picks the active range with the most bytes left
  and takes its upper half (aligned to 64 KiB), shrinking the victim's `end`.
  The victim notices at its next buffer flush, trims anything past its new
  end and stops — so slow connections never leave a long tail.
* Pieces smaller than `2 × min_segment_bytes` are never split (default 1 MiB).
* `release()` returns an unfinished remainder to the front of the pending
  queue (pause, retire, error).

A property test drives random sequences of claim/steal/advance/finish/release
and checks that written ∪ pending ∪ active-remaining always tiles
`[0, total)` exactly once.

## 3. Adaptive concurrency

`AdaptiveController` is a deliberately simple, explainable hill climber. Every
decision is recorded with a human-readable reason and shown in the UI.

1. Start at `min` (Balanced profile: 2), or at the level learned for the
   host in previous downloads.
2. Measurement windows are 250 ms **and** at least 1 MiB of received data
   (at most 4 s). Rates count bytes as they arrive from the network, not
   when workers flush to disk; workers also flush every 500 ms. Before this,
   a slow line (~4 Mbit/s, found on a real Windows PC) read as 0 bit/s in
   most windows and the controller probed blindly. After each change the engine waits
   max(window, 3 × time-to-first-byte) before measuring — new connections need
   handshakes and slow start, which take longer on high-latency links.
3. Gain ≥ 10 % → keep climbing (double if gain ≥ 50 %, else +25 %).
4. Gain < 10 % → **revert** to the previous level and keep that level as a
   ceiling for 15 s. Extra connections that do not add throughput only add
   server load.
5. HTTP 429/503 from any worker wakes the controller immediately and halves
   the level; the new level is a ceiling for 60 s. Further 429s that arrive
   while still settling after a reduction are echoes of the same overshoot
   and are ignored. Workers above the new level retire instead of retrying.
6. While holding: a sustained ±30 % throughput shift, or every 10 s,
   triggers a single +1 re-probe.

Ceilings and re-probe intervals are wall-clock based: with the first
version (counted in windows) shortening the window from 1 s to 250 ms made
the controller re-test a connection-limited server four times as often.
7. When little work is left, connections are shed (`useful_parallelism`).

Workers retire cooperatively: a worker checks after each flush whether more
workers are alive than the target and, if so, atomically gives up its slot and
returns its remainder to the pool.

Limits: per-download (`max`), per host and global (semaphores in `Limits`).
Per-host results are folded into `host_profiles` and used as the starting
point next time.

## 4. Disk pipeline

Network tasks never touch the disk. They accumulate `write_buffer_bytes`
(256 KiB default), trim to their current end, and send `(offset, Bytes)` into a
**bounded** channel (`max_inflight_write_bytes / write_buffer_bytes`
entries, 32 MiB default). The channel bound *is* the backpressure and the
memory cap.

A dedicated thread performs positioned writes (`pwrite` on Unix,
`seek_write` on Windows), so workers never contend on a file cursor. The
writer is the **only** component that records which ranges are on disk.

The temporary file is `<name>.velocity.part`, preallocated to its final size
when the length is known. Finalization renames it atomically to the final
name; if a file appeared there meanwhile, a unique ` (n)` name is chosen —
existing files are never overwritten.

## 5. Checkpoints, pause, resume, recovery

Every `checkpoint_interval_ms` (1 s) the engine sends a `Sync` message through
the writer channel. The writer `fsync`s data, then replies with its written
`RangeSet`; only then is `<name>.velocity.json` replaced (temp + rename). So
a checkpoint never claims bytes that are not durably on disk.

* **Pause** = stop workers, drain the writer, final checkpoint.
* **Resume** = start the same target again, which runs the crash-recovery
  path: `reconcile()` restarts from zero if the source changed (length/ETag/
  Last-Modified), if there is no validator to prove it did not, or if the
  server no longer supports ranges; and it **truncates** checkpoint claims to
  the actual partial-file length.
* During transfer, every `206` is checked: `Content-Range` start must equal the
  requested offset and the total must match; a different ETag aborts the
  download (`SourceChanged`) and deletes the partial data.

## 6. Retries

`RetryPolicy`: exponential backoff (250 ms base, 30 s cap) with jitter in
`[ceil/2, ceil]`, `Retry-After` honoured (capped at 120 s, +≤20 % jitter).
Classification: timeouts, connection errors, premature EOF, 5xx → transient;
429/503 → rate-limited (also feeds the controller); 4xx, policy violations,
integrity errors, disk errors → permanent. The attempt counter resets when a
retry made progress, and a download fails after `max_attempts` consecutive
failures without progress (it stays resumable).

Servers without range support restart from byte 0 on retry and discard the
bytes already written.

## 7. Verification

Before rename: the written set must cover `[0, total)` with no gaps, the file
length must equal the total, and (optional / when an expected hash is given)
SHA-256 must match. A download that fails verification is never renamed and
never recorded as completed (`velocity-storage::mark_completed` additionally
re-checks the file size on disk).
