# VELOCITY benchmark summary

- **arch**: x86_64
- **cpu**: Intel(R) Xeon(R) Processor @ 2.30GHz
- **cpus**: 2
- **curl**: curl 8.5.0 (x86_64-pc-linux-gnu) libcurl/8.5.0 OpenSSL/3.0.13 zlib/1.3.1.zlib-ng brotli/1.1.0 zstd/1.5.5 libidn2/2.3.7 libpsl/0.21.2 (+libidn2/2.3.7) libssh/0.10.6/openssl/zlib nghttp2/1.59.0 librtmp/2.3 OpenLDAP/2.6.10
- **memory**: 8216068 kB
- **os**: linux
- **velocity**: 0.1.0
- **wget**: GNU Wget 1.21.4 built on linux-gnu.

## link-10mbit-80ms — 5 MiB

10 Mbit/s shared link, 80 ms TTFB per request

Server query: `pool=l10&pool_rate=1250000&latency_ms=80`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-fixed-1 | 10 | 0 | 4.31 | 4.31 | 0.001 | 9.7 | 0.02 | 1 | 0 |
| velocity-fixed-8 | 10 | 0 | 4.31 | 4.36 | 0.022 | 9.7 | 0.02 | 8 | 0 |
| velocity-adaptive | 10 | 0 | 4.41 | 4.42 | 0.034 | 9.5 | 0.02 | 2 | 0 |
| curl | 10 | 0 | 4.23 | 4.25 | 0.005 | 9.9 | 0.02 | 1 | 0 |

## link-100mbit-40ms — 50 MiB

100 Mbit/s shared link, 40 ms TTFB per request

Server query: `pool=l100&pool_rate=12500000&latency_ms=40`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-fixed-1 | 10 | 0 | 4.24 | 4.24 | 0.001 | 99.0 | 0.09 | 1 | 0 |
| velocity-fixed-4 | 10 | 0 | 4.24 | 4.25 | 0.008 | 98.9 | 0.10 | 4 | 0 |
| velocity-fixed-8 | 10 | 0 | 4.24 | 4.26 | 0.007 | 99.0 | 0.08 | 8 | 0 |
| velocity-adaptive | 10 | 0 | 4.26 | 4.27 | 0.005 | 98.4 | 0.08 | 4 | 0 |
| curl | 10 | 0 | 4.19 | 4.21 | 0.006 | 100.0 | 0.08 | 1 | 0 |

## link-500mbit-20ms — 200 MiB

500 Mbit/s shared link, 20 ms TTFB per request

Server query: `pool=l500&pool_rate=62500000&latency_ms=20`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-fixed-1 | 10 | 0 | 3.35 | 3.38 | 0.010 | 500.3 | 0.21 | 1 | 0 |
| velocity-fixed-4 | 10 | 0 | 3.36 | 3.38 | 0.010 | 499.7 | 0.23 | 4 | 0 |
| velocity-fixed-8 | 10 | 0 | 3.36 | 3.38 | 0.011 | 499.4 | 0.23 | 8 | 0 |
| velocity-adaptive | 10 | 0 | 3.38 | 3.38 | 0.010 | 499.0 | 0.25 | 4 | 0 |
| curl | 10 | 0 | 3.33 | 3.34 | 0.001 | 503.2 | 0.18 | 1 | 0 |

## link-1gbit-10ms — 400 MiB

1 Gbit/s shared link, 10 ms TTFB per request

Server query: `pool=l1000&pool_rate=125000000&latency_ms=10`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-fixed-1 | 10 | 0 | 3.34 | 3.38 | 0.022 | 1006.0 | 0.36 | 1 | 0 |
| velocity-fixed-4 | 10 | 0 | 3.38 | 3.38 | 0.018 | 993.6 | 0.41 | 4 | 0 |
| velocity-fixed-8 | 10 | 0 | 3.34 | 3.36 | 0.007 | 1004.5 | 0.42 | 8 | 0 |
| velocity-adaptive | 10 | 0 | 3.38 | 3.39 | 0.024 | 1002.6 | 0.40 | 4 | 0 |
| curl | 10 | 0 | 3.32 | 3.34 | 0.006 | 1009.4 | 0.33 | 1 | 0 |

## per-conn-capped-12mbit — 25 MiB

100 Mbit/s link but the server caps each connection at 12 Mbit/s (common for file hosts/CDNs)

Server query: `pool=pc&pool_rate=12500000&rate=1500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-fixed-1 | 10 | 0 | 17.49 | 17.50 | 0.001 | 12.0 | 0.08 | 1 | 0 |
| velocity-fixed-2 | 10 | 0 | 8.76 | 8.76 | 0.001 | 23.9 | 0.05 | 2 | 0 |
| velocity-fixed-4 | 10 | 0 | 4.39 | 4.39 | 0.002 | 47.8 | 0.04 | 4 | 0 |
| velocity-fixed-8 | 10 | 0 | 2.29 | 2.29 | 0.002 | 91.5 | 0.04 | 8 | 0 |
| velocity-fixed-16 | 10 | 0 | 2.24 | 2.25 | 0.003 | 93.5 | 0.05 | 16 | 0 |
| velocity-adaptive | 10 | 0 | 5.44 | 5.61 | 0.085 | 38.6 | 0.05 | 4 | 0 |
| curl | 10 | 0 | 17.48 | 17.48 | 0.007 | 12.0 | 0.08 | 1 | 0 |

## server-max-4-conns — 25 MiB

per-connection cap 12 Mbit/s and the server answers 429 above 4 concurrent connections

Server query: `pool=m4&max_conns=4&rate=1500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-fixed-4 | 10 | 0 | 4.39 | 4.39 | 0.001 | 47.8 | 0.04 | 4 | 0 |
| velocity-fixed-8 | 10 | 0 | 4.65 | 5.59 | 0.304 | 45.2 | 0.05 | 8 | 121 |
| velocity-fixed-16 | 10 | 0 | 4.73 | 5.81 | 0.352 | 44.6 | 0.06 | 16 | 243 |
| velocity-adaptive | 10 | 0 | 5.59 | 5.61 | 0.085 | 38.6 | 0.05 | 4 | 0 |

## unstable-100mbit — 50 MiB

100 Mbit/s link, 20% of bodies cut mid-transfer, 5% HTTP 500

Server query: `pool=un&pool_rate=12500000&latency_ms=40&cut_rate=0.2&err_rate=0.05`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-fixed-1 | 10 | 0 | 4.24 | 4.59 | 0.150 | 99.0 | 0.08 | 1 | 4 |
| velocity-fixed-8 | 10 | 0 | 4.26 | 4.27 | 0.014 | 98.6 | 0.09 | 8 | 13 |
| velocity-adaptive | 10 | 0 | 4.26 | 5.00 | 0.235 | 98.4 | 0.09 | 4 | 7 |
| curl | 10 | 2 | 4.19 | 4.19 | 0.001 | 100.0 | 0.08 | 1 | 0 |
| wget | 10 | 1 | 4.19 | 7.18 | 1.012 | 100.1 | 0.06 | 1 | 0 |
