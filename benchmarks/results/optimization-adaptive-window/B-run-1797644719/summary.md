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
| velocity-fixed-8 | 10 | 0 | 4.31 | 4.36 | 0.027 | 9.7 | 0.02 | 8 | 0 |
| velocity-adaptive | 10 | 0 | 4.39 | 4.42 | 0.049 | 9.7 | 0.02 | 2 | 0 |
| curl | 10 | 0 | 4.23 | 4.24 | 0.005 | 9.9 | 0.02 | 1 | 0 |
