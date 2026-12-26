# VELOCITY benchmark summary

- **arch**: x86_64
- **aria2**: aria2 version 1.37.0
- **cpu**: Intel(R) Xeon(R) Processor @ 2.10GHz
- **cpus**: 2
- **curl**: curl 8.5.0 (x86_64-pc-linux-gnu) libcurl/8.5.0 OpenSSL/3.0.13 zlib/1.3.1.zlib-ng brotli/1.1.0 zstd/1.5.5 libidn2/2.3.7 libpsl/0.21.2 (+libidn2/2.3.7) libssh/0.10.6/openssl/zlib nghttp2/1.59.0 librtmp/2.3 OpenLDAP/2.6.10
- **memory**: 8216084 kB
- **node**: v22.23.5
- **os**: linux
- **unavailable_tools**: 
- **velocity**: 0.4.0
- **wget**: GNU Wget 1.21.4 built on linux-gnu.

## comp-per-conn-capped — 25 MiB

server caps each connection at 12 Mbit/s on a 100 Mbit/s link, 25 MiB

Server query: `pool=cp&pool_rate=12500000&rate=1500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 6 | 0 | 3.03 | 3.07 | 0.047 | 69.9 | 0.06 | 14 | 16 | 0 | 1.00 |
| velocity-fixed-8 | 6 | 0 | 2.29 | 2.30 | 0.001 | 91.5 | 0.04 | 10 | 8 | 0 | 1.02 |
| aria2-x16 | 6 | 0 | 2.16 | 2.17 | 0.005 | 96.9 | 0.07 | 32 | 16 | 0 | 1.00 |

## comp-conn-limited — 25 MiB

server answers 429 above 4 concurrent connections, 12 Mbit/s each, 25 MiB

Server query: `pool=cq&max_conns=4&rate=1500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 6 | 0 | 5.80 | 5.83 | 0.186 | 36.2 | 0.07 | 9 | 8 | 16 | 1.02 |
| velocity-fixed-8 | 6 | 0 | 4.73 | 4.83 | 0.067 | 44.5 | 0.06 | 9 | 8 | 72 | 1.01 |
| aria2-x16 | 6 | 0 | 4.91 | 4.92 | 0.020 | 42.9 | 0.06 | 21 | 16 | 0 | 1.00 |
