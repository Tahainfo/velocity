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

## comp-resume — 50 MiB

killed after 2 s, then restarted (curl -C -, aria2 -c, VELOCITY checkpoint), 100 Mbit/s, 50 MiB

Server query: `pool=cr&pool_rate=12500000&latency_ms=30`

| tool | runs | fail | median s | p95 s | stddev s | median Mbit/s | median CPU s | peak RSS MB | conns | retries | bytes sent / size |
|---|---|---|---|---|---|---|---|---|---|---|---|
| velocity-adaptive | 6 | 0 | 4.50 | 4.65 | 0.104 | 95.4 | 0.09 | 9 | 4 | 0 | 1.06 |
| velocity-fixed-8 | 6 | 0 | 4.51 | 4.67 | 0.123 | 93.1 | 0.11 | 10 | 8 | 0 | 1.06 |
| curl | 6 | 0 | 4.20 | 4.26 | 0.026 | 100.0 | 0.08 | 10 | 1 | 0 | 1.00 |
