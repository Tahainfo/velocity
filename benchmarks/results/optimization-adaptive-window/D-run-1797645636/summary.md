# VELOCITY benchmark summary

- **arch**: x86_64
- **cpu**: Intel(R) Xeon(R) Processor @ 2.30GHz
- **cpus**: 2
- **curl**: curl 8.5.0 (x86_64-pc-linux-gnu) libcurl/8.5.0 OpenSSL/3.0.13 zlib/1.3.1.zlib-ng brotli/1.1.0 zstd/1.5.5 libidn2/2.3.7 libpsl/0.21.2 (+libidn2/2.3.7) libssh/0.10.6/openssl/zlib nghttp2/1.59.0 librtmp/2.3 OpenLDAP/2.6.10
- **memory**: 8216068 kB
- **os**: linux
- **velocity**: 0.1.0
- **wget**: GNU Wget 1.21.4 built on linux-gnu.

## exp-window-per-conn — 25 MiB

EXPERIMENT adaptive window length; per-connection 12 Mbit/s cap, 100 Mbit/s link

Server query: `pool=ew1&pool_rate=12500000&rate=1500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive-w1000 | 10 | 0 | 5.59 | 5.61 | 0.069 | 37.5 | 0.05 | 4 | 0 |
| velocity-adaptive-w250 | 10 | 0 | 3.37 | 3.43 | 0.046 | 63.1 | 0.05 | 8 | 0 |

## exp-window-max4 — 25 MiB

EXPERIMENT adaptive window length; 429 above 4 connections

Server query: `pool=ew3&max_conns=4&rate=1500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive-w1000 | 10 | 0 | 5.59 | 6.26 | 0.238 | 37.5 | 0.06 | 4 | 1 |
| velocity-adaptive-w250 | 10 | 0 | 6.11 | 8.60 | 0.825 | 34.4 | 0.07 | 8 | 24 |
