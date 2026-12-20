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
| velocity-adaptive | 10 | 0 | 0.07 | 0.08 | 0.002 | 113.6 | 0.01 | 8 | 2 | 0 | 1.00 |
| velocity-fixed-8 | 10 | 0 | 0.07 | 0.07 | 0.001 | 115.1 | 0.01 | 8 | 8 | 0 | 1.00 |
