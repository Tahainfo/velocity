# VELOCITY benchmark summary

- **arch**: x86_64
- **cpu**: Intel(R) Xeon(R) Processor @ 2.30GHz
- **cpus**: 2
- **curl**: curl 8.5.0 (x86_64-pc-linux-gnu) libcurl/8.5.0 OpenSSL/3.0.13 zlib/1.3.1.zlib-ng brotli/1.1.0 zstd/1.5.5 libidn2/2.3.7 libpsl/0.21.2 (+libidn2/2.3.7) libssh/0.10.6/openssl/zlib nghttp2/1.59.0 librtmp/2.3 OpenLDAP/2.6.10
- **memory**: 8216068 kB
- **os**: linux
- **velocity**: 0.1.0
- **wget**: GNU Wget 1.21.4 built on linux-gnu.

## per-conn-capped-12mbit — 25 MiB

100 Mbit/s link but the server caps each connection at 12 Mbit/s (common for file hosts/CDNs)

Server query: `pool=pc&pool_rate=12500000&rate=1500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-fixed-4 | 10 | 0 | 4.39 | 4.39 | 0.002 | 47.8 | 0.05 | 4 | 0 |
| velocity-fixed-8 | 10 | 0 | 2.29 | 2.29 | 0.001 | 91.6 | 0.03 | 8 | 0 |
| velocity-adaptive | 10 | 0 | 5.44 | 5.61 | 0.084 | 38.6 | 0.05 | 4 | 0 |
| curl | 10 | 0 | 17.47 | 17.48 | 0.007 | 12.0 | 0.08 | 1 | 0 |
