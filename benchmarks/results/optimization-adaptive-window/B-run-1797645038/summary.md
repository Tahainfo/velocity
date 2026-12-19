# VELOCITY benchmark summary

- **arch**: x86_64
- **cpu**: Intel(R) Xeon(R) Processor @ 2.30GHz
- **cpus**: 2
- **curl**: curl 8.5.0 (x86_64-pc-linux-gnu) libcurl/8.5.0 OpenSSL/3.0.13 zlib/1.3.1.zlib-ng brotli/1.1.0 zstd/1.5.5 libidn2/2.3.7 libpsl/0.21.2 (+libidn2/2.3.7) libssh/0.10.6/openssl/zlib nghttp2/1.59.0 librtmp/2.3 OpenLDAP/2.6.10
- **memory**: 8216068 kB
- **os**: linux
- **velocity**: 0.1.0
- **wget**: GNU Wget 1.21.4 built on linux-gnu.

## link-100mbit-40ms — 50 MiB

100 Mbit/s shared link, 40 ms TTFB per request

Server query: `pool=l100&pool_rate=12500000&latency_ms=40`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-fixed-4 | 10 | 0 | 4.24 | 4.25 | 0.005 | 98.9 | 0.10 | 4 | 0 |
| velocity-fixed-8 | 10 | 0 | 4.25 | 4.26 | 0.006 | 98.6 | 0.10 | 8 | 0 |
| velocity-adaptive | 10 | 0 | 4.26 | 4.27 | 0.005 | 98.4 | 0.08 | 4 | 0 |
| curl | 10 | 0 | 4.19 | 4.20 | 0.001 | 100.0 | 0.09 | 1 | 0 |
