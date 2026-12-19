# VELOCITY benchmark summary

- **arch**: x86_64
- **cpu**: Intel(R) Xeon(R) Processor @ 2.30GHz
- **cpus**: 2
- **curl**: curl 8.5.0 (x86_64-pc-linux-gnu) libcurl/8.5.0 OpenSSL/3.0.13 zlib/1.3.1.zlib-ng brotli/1.1.0 zstd/1.5.5 libidn2/2.3.7 libpsl/0.21.2 (+libidn2/2.3.7) libssh/0.10.6/openssl/zlib nghttp2/1.59.0 librtmp/2.3 OpenLDAP/2.6.10
- **memory**: 8216068 kB
- **os**: linux
- **velocity**: 0.1.0
- **wget**: GNU Wget 1.21.4 built on linux-gnu.

## unthrottled-loopback-1g — 1024 MiB

no shaping: measures engine + disk overhead ceiling on this machine

Server query: ``

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-fixed-1 | 5 | 0 | 1.00 | 1.19 | 0.108 | 8574.0 | 0.63 | 1 | 0 |
| velocity-fixed-4 | 5 | 0 | 0.98 | 1.14 | 0.091 | 8782.2 | 0.68 | 4 | 0 |
| velocity-fixed-8 | 5 | 0 | 1.10 | 1.24 | 0.078 | 7838.3 | 0.93 | 8 | 0 |
| velocity-adaptive | 5 | 0 | 0.98 | 1.10 | 0.061 | 8739.5 | 0.71 | 4 | 0 |
| velocity-fixed-8-buf64k | 5 | 0 | 1.05 | 1.10 | 0.072 | 8194.2 | 0.81 | 8 | 0 |
| velocity-fixed-8-buf1m | 5 | 0 | 1.15 | 1.16 | 0.017 | 7446.5 | 1.02 | 8 | 0 |
| curl | 5 | 0 | 0.88 | 0.99 | 0.062 | 9799.4 | 0.66 | 1 | 0 |

## unthrottled-loopback-5g — 5120 MiB

no shaping, 5 GiB file

Server query: ``

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | conns | retries |
|---|---|---|---|---|---|---|---|---|---|
| velocity-fixed-8 | 2 | 0 | 5.32 | 5.32 | 0.694 | 9889.6 | 4.81 | 8 | 0 |
| velocity-adaptive | 2 | 0 | 5.05 | 5.05 | 0.483 | 9838.3 | 3.87 | 4 | 0 |
| curl | 2 | 0 | 4.89 | 4.89 | 0.229 | 9411.3 | 3.71 | 1 | 0 |
