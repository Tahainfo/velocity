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

## comp-unstable — 50 MiB

100 Mbit/s with 20 % of responses cut mid-body and 5 % HTTP 500, 50 MiB

Server query: `pool=cu&pool_rate=12500000&latency_ms=40&cut_rate=0.2&err_rate=0.05`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 6 | 0 | 4.23 | 4.30 | 0.032 | 99.2 | 0.13 | 9 | 4 | 1 | 1.00 |
| velocity-fixed-8 | 6 | 0 | 4.25 | 4.49 | 0.097 | 98.7 | 0.14 | 11 | 8 | 11 | 1.01 |
