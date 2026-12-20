# VELOCITY benchmark summary

- **arch**: x86_64
- **aria2**: aria2 version 1.37.0
- **cpu**: Intel(R) Xeon(R) Processor @ 2.10GHz
- **cpus**: 2
- **curl**: curl 8.5.0 (x86_64-pc-linux-gnu) libcurl/8.5.0 OpenSSL/3.0.13 zlib/1.3.1.zlib-ng brotli/1.1.0 zstd/1.5.5 libidn2/2.3.7 libpsl/0.21.2 (+libidn2/2.3.7) libssh/0.10.6/openssl/zlib nghttp2/1.59.0 librtmp/2.3 OpenLDAP/2.6.10
- **memory**: 8216064 kB
- **node**: v22.23.5
- **os**: linux
- **unavailable_tools**: 
- **velocity**: 0.1.0
- **wget**: GNU Wget 1.21.4 built on linux-gnu.

## comp-small-1m — 1 MiB

small file: 1 MiB over a 100 Mbit/s link, 30 ms TTFB (start-up overhead dominates)

Server query: `pool=cs&pool_rate=12500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 10 | 0 | 0.07 | 0.08 | 0.002 | 114.6 | 0.01 | 8 | 2 | 0 | 1.00 |
| velocity-fixed-8 | 10 | 0 | 0.07 | 0.08 | 0.001 | 113.8 | 0.01 | 8 | 8 | 0 | 1.00 |
| aria2-x16 | 10 | 0 | 0.09 | 0.09 | 0.003 | 94.3 | 0.02 | 18 | 16 | 0 | 1.00 |
| aria2-x1 | 10 | 0 | 0.09 | 0.09 | 0.002 | 94.4 | 0.02 | 18 | 1 | 0 | 1.00 |
| curl | 10 | 0 | 0.08 | 0.08 | 0.001 | 111.7 | 0.01 | 10 | 1 | 0 | 1.00 |
| chrome-native | 10 | 0 | 0.10 | 0.11 | 0.009 | 83.2 | – | – | 1 | 0 | 1.00 |

## comp-home-100m — 50 MiB

typical home line: shared 100 Mbit/s, 40 ms TTFB, 50 MiB

Server query: `pool=ch&pool_rate=12500000&latency_ms=40`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 10 | 0 | 4.22 | 4.26 | 0.015 | 99.4 | 0.13 | 9 | 4 | 0 | 1.00 |
| velocity-fixed-8 | 10 | 0 | 4.25 | 4.27 | 0.008 | 98.6 | 0.13 | 11 | 8 | 0 | 1.01 |
| aria2-x16 | 10 | 0 | 4.25 | 4.26 | 0.005 | 98.7 | 0.16 | 31 | 16 | 0 | 1.00 |
| aria2-x1 | 10 | 0 | 4.24 | 4.25 | 0.005 | 99.0 | 0.11 | 18 | 1 | 0 | 1.00 |
| curl | 10 | 0 | 4.20 | 4.21 | 0.004 | 100.0 | 0.11 | 10 | 1 | 0 | 1.00 |
| chrome-native | 10 | 0 | 4.24 | 4.25 | 0.009 | 98.9 | – | – | 1 | 0 | 1.00 |

## comp-high-latency — 25 MiB

slow, far server: shared 30 Mbit/s, 200 ms TTFB, 25 MiB

Server query: `pool=cl&pool_rate=3750000&latency_ms=200`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 6 | 0 | 7.31 | 7.53 | 0.123 | 28.7 | 0.10 | 8 | 5 | 0 | 1.00 |
| velocity-fixed-8 | 6 | 0 | 7.38 | 7.41 | 0.041 | 28.6 | 0.11 | 10 | 8 | 0 | 1.02 |
| aria2-x16 | 6 | 0 | 7.29 | 7.31 | 0.019 | 28.8 | 0.11 | 32 | 16 | 0 | 1.00 |
| aria2-x1 | 6 | 0 | 7.18 | 7.18 | 0.001 | 29.2 | 0.09 | 18 | 1 | 0 | 1.00 |
| curl | 6 | 0 | 7.15 | 7.15 | 0.001 | 29.3 | 0.09 | 10 | 1 | 0 | 1.00 |
| chrome-native | 6 | 0 | 7.19 | 7.19 | 0.007 | 29.2 | – | – | 1 | 0 | 1.00 |

## comp-per-conn-capped — 25 MiB

server caps each connection at 12 Mbit/s on a 100 Mbit/s link, 25 MiB

Server query: `pool=cp&pool_rate=12500000&rate=1500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 6 | 0 | 3.06 | 3.30 | 0.116 | 68.7 | 0.09 | 13 | 16 | 0 | 1.04 |
| velocity-fixed-8 | 6 | 0 | 2.30 | 2.30 | 0.002 | 91.3 | 0.05 | 10 | 8 | 0 | 1.02 |
| aria2-x16 | 6 | 0 | 2.18 | 2.19 | 0.011 | 96.3 | 0.10 | 32 | 16 | 0 | 1.00 |
| aria2-x1 | 6 | 0 | 17.50 | 17.50 | 0.004 | 12.0 | 0.09 | 18 | 1 | 0 | 1.00 |
| curl | 6 | 0 | 17.47 | 17.47 | 0.003 | 12.0 | 0.10 | 10 | 1 | 0 | 1.00 |
| chrome-native | 6 | 0 | 17.50 | 17.50 | 0.007 | 12.0 | – | – | 1 | 0 | 1.00 |

## comp-single-conn-server — 50 MiB

server without range support (single stream only), 100 Mbit/s, 50 MiB

Server query: `pool=cn&pool_rate=12500000&latency_ms=30&ranges=0`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 6 | 0 | 4.21 | 4.22 | 0.005 | 99.7 | 0.12 | 8 | 1 | 0 | 1.00 |
| velocity-fixed-8 | 6 | 0 | 4.21 | 4.22 | 0.004 | 99.7 | 0.12 | 8 | 1 | 0 | 1.00 |
| aria2-x16 | 6 | 0 | 4.31 | 4.32 | 0.006 | 97.4 | 0.12 | 18 | 16 | 0 | 1.00 |
| aria2-x1 | 6 | 0 | 4.23 | 4.24 | 0.005 | 99.2 | 0.11 | 18 | 1 | 0 | 1.00 |
| curl | 6 | 0 | 4.19 | 4.19 | 0.003 | 100.2 | 0.11 | 10 | 1 | 0 | 1.00 |
| chrome-native | 6 | 0 | 4.24 | 4.30 | 0.025 | 99.0 | – | – | 1 | 0 | 1.00 |

## comp-conn-limited — 25 MiB

server answers 429 above 4 concurrent connections, 12 Mbit/s each, 25 MiB

Server query: `pool=cq&max_conns=4&rate=1500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 6 | 0 | 5.78 | 5.81 | 0.512 | 36.6 | 0.09 | 8 | 8 | 12 | 1.01 |
| velocity-fixed-8 | 6 | 0 | 4.77 | 4.78 | 0.011 | 44.0 | 0.08 | 9 | 8 | 72 | 1.01 |
| aria2-x16 | 6 | 0 | 4.92 | 4.93 | 0.027 | 42.7 | 0.08 | 21 | 16 | 0 | 1.00 |
| aria2-x1 | 6 | 0 | 17.50 | 17.52 | 0.012 | 12.0 | 0.09 | 18 | 1 | 0 | 1.00 |
| curl | 6 | 0 | 17.47 | 17.47 | 0.001 | 12.0 | 0.10 | 10 | 1 | 0 | 1.00 |

## comp-unstable — 50 MiB

100 Mbit/s with 20 % of responses cut mid-body and 5 % HTTP 500, 50 MiB

Server query: `pool=cu&pool_rate=12500000&latency_ms=40&cut_rate=0.2&err_rate=0.05`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 6 | 0 | 4.23 | 4.24 | 0.011 | 99.4 | 0.13 | 8 | 4 | 9 | 1.00 |
| velocity-fixed-8 | 6 | 0 | 4.27 | 4.50 | 0.106 | 98.6 | 0.14 | 10 | 8 | 19 | 1.01 |
| aria2-x16 | 6 | 0 | 4.27 | 4.35 | 0.038 | 98.5 | 0.15 | 31 | 16 | 0 | 1.00 |
| aria2-x1 | 6 | 0 | 4.24 | 4.25 | 0.005 | 99.0 | 0.12 | 18 | 1 | 0 | 1.00 |
| curl | 6 | 1 | 4.20 | 4.20 | 0.001 | 100.0 | 0.11 | 10 | 1 | 0 | 1.00 |
| chrome-native | 6 | 0 | 4.24 | 4.26 | 0.014 | 99.0 | – | – | 1 | 0 | 1.00 |

## comp-resume — 50 MiB

killed after 2 s, then restarted (curl -C -, aria2 -c, VELOCITY checkpoint), 100 Mbit/s, 50 MiB

Server query: `pool=cr&pool_rate=12500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 6 | 0 | 5.25 | 5.26 | 0.019 | 79.9 | 0.09 | 9 | 4 | 0 | 1.24 |
| velocity-fixed-8 | 6 | 0 | 5.35 | 5.36 | 0.013 | 78.3 | 0.10 | 10 | 8 | 0 | 1.26 |
| aria2-x16 | 6 | 0 | 6.33 | 6.33 | 0.005 | 66.3 | 0.14 | 31 | 16 | 0 | 1.48 |
| aria2-x1 | 6 | 0 | 6.24 | 6.26 | 0.013 | 67.3 | 0.11 | 18 | 1 | 0 | 1.48 |
| curl | 6 | 0 | 4.19 | 4.20 | 0.004 | 100.1 | 0.06 | 10 | 1 | 0 | 1.00 |

## comp-4-simultaneous — 25 MiB

4 downloads at once sharing a 100 Mbit/s link, 12 Mbit/s per connection, 4 x 25 MiB

Server query: `pool=cm&pool_rate=12500000&rate=1500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 5 | 0 | 9.39 | 11.47 | 1.033 | 89.3 | 0.32 | 9 | 4 | 0 | 1.01 |
| velocity-fixed-8 | 5 | 0 | 8.76 | 8.79 | 0.014 | 95.8 | 0.33 | 10 | 8 | 0 | 1.02 |
| aria2-x16 | 5 | 0 | 8.71 | 8.76 | 0.025 | 96.3 | 0.37 | 32 | 16 | 0 | 1.00 |
| aria2-x1 | 5 | 0 | 17.81 | 17.83 | 0.015 | 47.1 | 0.30 | 18 | 1 | 0 | 1.00 |
| curl | 5 | 0 | 17.71 | 17.73 | 0.016 | 47.4 | 0.29 | 10 | 1 | 0 | 1.00 |

## comp-large-1g — 1024 MiB

large file: 1 GiB over a 1 Gbit/s link

Server query: `pool=cg&pool_rate=125000000&latency_ms=10`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 5 | 0 | 8.58 | 8.62 | 0.019 | 1000.8 | 1.45 | 22 | 4 | 0 | 1.00 |
| velocity-fixed-8 | 5 | 0 | 8.59 | 8.61 | 0.012 | 999.8 | 1.51 | 21 | 8 | 0 | 1.00 |
| aria2-x16 | 5 | 0 | 8.95 | 8.96 | 0.028 | 960.1 | 1.57 | 31 | 16 | 0 | 1.00 |
| aria2-x1 | 5 | 0 | 8.91 | 8.95 | 0.023 | 963.8 | 1.29 | 18 | 1 | 0 | 1.00 |
| curl | 5 | 0 | 8.57 | 8.58 | 0.008 | 1002.1 | 1.21 | 10 | 1 | 0 | 1.00 |
| chrome-native | 5 | 0 | 8.89 | 8.94 | 0.031 | 966.3 | – | – | 1 | 0 | 1.00 |
