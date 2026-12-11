# What the city-builder spikes printed

The output of the [spikes](../README.md) behind [the proposal](../../../city-builder.md), as printed, on an
Apple M5 Pro (macOS, Metal) on 2026-12-11. Other sessions were at work on the machine: the load average is
given with each run. A record: left as printed, only the headings made one level smaller.

## city_sim, run 1 (`cargo run --release -- all`, 11:28 to 11:29, load average 1.9 to 4.0)

The commute's first row (1 km, 3,000 citizens) was added after this run; run 2 has it.

### network: road cells a player drew, and the graph derived from them
| blocks | map | road cells | nodes | edges | lanes | lane km | lots | draw | graph from cells | parts (components) |
|---|---|---|---|---|---|---|---|---|---|---|
| 16 x 16 | 1.0 x 1.0 km | 3901 | 280 | 507 | 1014 | 66 | 3114 | 0.07 ms | 0.05 ms | 0.003 ms |
| 32 x 32 | 2.1 x 2.1 km | 15005 | 1072 | 1971 | 3942 | 254 | 11962 | 0.05 ms | 0.18 ms | 0.013 ms |
| 64 x 64 | 4.1 x 4.1 km | 58671 | 4167 | 7720 | 15440 | 995 | 46784 | 0.15 ms | 0.64 ms | 0.060 ms |
| 128 x 128 | 8.2 x 8.2 km | 233634 | 16459 | 30817 | 61634 | 3967 | 186358 | 0.69 ms | 1.74 ms | 0.215 ms |

### routing: one trip by A*, one field by Dijkstra (every node to one place)
| blocks | nodes | A*: a trip | nodes looked at | lanes in a route | a field | a field's bytes |
|---|---|---|---|---|---|---|
| 16 x 16 | 280 | 2.1 us | 29 | 11 | 0.01 ms | 2 KB |
| 32 x 32 | 1072 | 5.7 us | 87 | 22 | 0.04 ms | 8 KB |
| 64 x 64 | 4167 | 16.9 us | 305 | 43 | 0.13 ms | 32 KB |
| 128 x 128 | 16459 | 55.9 us | 1222 | 86 | 0.45 ms | 128 KB |

### flow: cars that drive crossing to crossing for ever (each asks for a new route on arrival)
| blocks | cars | on the roads | a step: median | p99 | slowest | mean speed | turns a step | arrived (all steps) | cars waiting to enter (most) | hash |
|---|---|---|---|---|---|---|---|---|---|---|
| 64 x 64 | 10000 | 9999 | 0.039 ms | 0.084 ms | 0.150 ms | 7 km/h | 8 | 312 | 4447 | 932cdcc92bca3951 |
| 128 x 128 | 10000 | 10000 | 0.077 ms | 0.204 ms | 0.489 ms | 13 km/h | 17 | 149 | 1563 | 90ab8f96b345f07a |
| 128 x 128 | 50000 | 50000 | 0.268 ms | 0.451 ms | 0.734 ms | 6 km/h | 32 | 369 | 25483 | de5d5fee5d03c5d0 |
| 128 x 128 | 100000 | 99981 | 0.566 ms | 0.812 ms | 1.152 ms | 2 km/h | 23 | 365 | 68694 | 69454279312ad69c |
| 64 x 64 | 50000 | 47994 | 0.261 ms | 0.311 ms | 0.364 ms | 1 km/h | 3 | 264 | 40813 | 3d5d23b88643be86 |

### edit: the player removes the busiest road segment while the cars drive
| blocks | cars | cars on it | cars whose route used it (eager scan) | the scan | parts again | graph again from cells | re-routed at their next crossing | the slowest step after | the step before |
|---|---|---|---|---|---|---|---|---|---|
| 64 x 64 | 10000 | 9 | 652 | 0.23 ms | 0.23 ms | 0.38 ms | 4 | 0.152 ms | 0.041 ms |
| 128 x 128 | 50000 | 9 | 1965 | 3.29 ms | 0.71 ms | 1.37 ms | 5 | 0.630 ms | 0.273 ms |
| 128 x 128 | 100000 | 12 | 4017 | 8.63 ms | 0.86 ms | 1.35 ms | 2 | 1.162 ms | 0.577 ms |

### growth: lots that grow from nothing by rule, 64 looked at a step
| blocks | lots | steps until six passes change nothing | a step: mean | slowest | lots changed | most in one step | residents | jobs | one park's coverage | all coverage again | parts again after an edit | hash |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 32 x 32 | 11962 | 3949 | 0.0003 ms | 0.009 ms | 29404 | 64 | 99370 | 59690 | 0.001 ms | 0.1 ms | 0.01 ms | d9e1c461129648aa |
| 64 x 64 | 46784 | 15403 | 0.0003 ms | 0.011 ms | 112845 | 64 | 381172 | 228766 | 0.001 ms | 0.7 ms | 0.04 ms | c1e9ff2ad0fe962e |
| 128 x 128 | 186358 | 49762 | 0.0003 ms | 0.014 ms | 447068 | 64 | 1510612 | 906430 | 0.002 ms | 3.0 ms | 0.18 ms | f141f61c6a90d159 |

### commute: a morning; citizens leave home over one minute (3,600 steps) and drive, walk, or go by a way not drawn above the cap of cars
| blocks | citizens | cap of cars | lots | a step: mean | p99 | slowest | most cars | drove | walked | not drawn | most waiting for a route | most waiting for room | at work after 9,000 steps | hash |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 64 x 64 | 10000 | 16384 | 46784 | 0.049 ms | 0.169 ms | 0.309 ms | 9341 | 9345 | 618 | 0 | 11 | 238 | 40 | c046e03dad0fc8fb |
| 128 x 128 | 50000 | 16384 | 186358 | 0.214 ms | 1.465 ms | 2.279 ms | 16666 | 16666 | 904 | 32430 | 29 | 320 | 213 | 232049df5cbca217 |
| 128 x 128 | 100000 | 16384 | 186358 | 0.233 ms | 2.188 ms | 3.275 ms | 16880 | 16880 | 1806 | 81314 | 48 | 506 | 700 | 9b471ec772aaf648 |
| 128 x 128 | 100000 | 100000 | 186358 | 1.302 ms | 3.251 ms | 7.621 ms | 97761 | 97777 | 1806 | 0 | 48 | 2356 | 118 | 95492fae6a78320b |

```text
hash flow    | 16 blocks, 2,000 cars, 3,000 steps     | 25880efb14ad99bc
hash flow    | 64 blocks, 20,000 cars, 600 steps      | 0cd56a66aa27b943
hash edit    | 32 blocks, 5,000 cars, 2,000 steps     | 55c19164275959e8
hash growth  | 64 blocks, 20,000 steps                | e2d6b8265244ddaf
hash commute | 32 blocks, 10,000 citizens, cap 4,096, 3,000 steps | e428b366f34f2898
```

## city_sim, run 2 (`cargo run --release -- all`, 11:37 to 11:39, load average 3.4 to 4.2)

### network: road cells a player drew, and the graph derived from them
| blocks | map | road cells | nodes | edges | lanes | lane km | lots | draw | graph from cells | parts (components) |
|---|---|---|---|---|---|---|---|---|---|---|
| 16 x 16 | 1.0 x 1.0 km | 3901 | 280 | 507 | 1014 | 66 | 3114 | 0.01 ms | 0.02 ms | 0.001 ms |
| 32 x 32 | 2.1 x 2.1 km | 15005 | 1072 | 1971 | 3942 | 254 | 11962 | 0.03 ms | 0.07 ms | 0.005 ms |
| 64 x 64 | 4.1 x 4.1 km | 58671 | 4167 | 7720 | 15440 | 995 | 46784 | 0.10 ms | 0.27 ms | 0.027 ms |
| 128 x 128 | 8.2 x 8.2 km | 233634 | 16459 | 30817 | 61634 | 3967 | 186358 | 0.38 ms | 1.06 ms | 0.129 ms |

### routing: one trip by A*, one field by Dijkstra (every node to one place)
| blocks | nodes | A*: a trip | nodes looked at | lanes in a route | a field | a field's bytes |
|---|---|---|---|---|---|---|
| 16 x 16 | 280 | 1.2 us | 29 | 11 | 0.01 ms | 2 KB |
| 32 x 32 | 1072 | 4.0 us | 87 | 22 | 0.03 ms | 8 KB |
| 64 x 64 | 4167 | 14.4 us | 305 | 43 | 0.11 ms | 32 KB |
| 128 x 128 | 16459 | 57.6 us | 1222 | 86 | 0.47 ms | 128 KB |

### flow: cars that drive crossing to crossing for ever (each asks for a new route on arrival)
| blocks | cars | on the roads | a step: median | p99 | slowest | mean speed | turns a step | arrived (all steps) | cars waiting to enter (most) | hash |
|---|---|---|---|---|---|---|---|---|---|---|
| 64 x 64 | 10000 | 9999 | 0.040 ms | 0.089 ms | 0.153 ms | 7 km/h | 8 | 312 | 4447 | 932cdcc92bca3951 |
| 128 x 128 | 10000 | 10000 | 0.078 ms | 0.208 ms | 0.476 ms | 13 km/h | 17 | 149 | 1563 | 90ab8f96b345f07a |
| 128 x 128 | 50000 | 50000 | 0.270 ms | 0.483 ms | 0.738 ms | 6 km/h | 32 | 369 | 25483 | de5d5fee5d03c5d0 |
| 128 x 128 | 100000 | 99981 | 1.150 ms | 14.423 ms | 21.586 ms | 2 km/h | 23 | 365 | 68694 | 69454279312ad69c |
| 64 x 64 | 50000 | 47994 | 0.278 ms | 0.528 ms | 1.255 ms | 1 km/h | 3 | 264 | 40813 | 3d5d23b88643be86 |

### edit: the player removes the busiest road segment while the cars drive
| blocks | cars | cars on it | cars whose route used it (eager scan) | the scan | parts again | graph again from cells | re-routed at their next crossing | the slowest step after | the step before |
|---|---|---|---|---|---|---|---|---|---|
| 64 x 64 | 10000 | 9 | 652 | 0.19 ms | 0.24 ms | 0.38 ms | 4 | 0.153 ms | 0.042 ms |
| 128 x 128 | 50000 | 9 | 1965 | 2.73 ms | 0.80 ms | 1.47 ms | 5 | 1.285 ms | 0.330 ms |
| 128 x 128 | 100000 | 12 | 4017 | 5.51 ms | 0.86 ms | 1.47 ms | 2 | 1.127 ms | 0.607 ms |

### growth: lots that grow from nothing by rule, 64 looked at a step
| blocks | lots | steps until six passes change nothing | a step: mean | slowest | lots changed | most in one step | residents | jobs | one park's coverage | all coverage again | parts again after an edit | hash |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 32 x 32 | 11962 | 3949 | 0.0003 ms | 0.010 ms | 29404 | 64 | 99370 | 59690 | 0.001 ms | 0.2 ms | 0.01 ms | d9e1c461129648aa |
| 64 x 64 | 46784 | 15403 | 0.0003 ms | 0.011 ms | 112845 | 64 | 381172 | 228766 | 0.001 ms | 0.7 ms | 0.04 ms | c1e9ff2ad0fe962e |
| 128 x 128 | 186358 | 49762 | 0.0003 ms | 0.011 ms | 447068 | 64 | 1510612 | 906430 | 0.001 ms | 3.1 ms | 0.19 ms | f141f61c6a90d159 |

### commute: a morning; citizens leave home over one minute (3,600 steps) and drive, walk, or go by a way not drawn above the cap of cars
| blocks | citizens | cap of cars | lots | a step: mean | p99 | slowest | most cars | drove | walked | not drawn | most waiting for a route | most waiting for room | at work after 9,000 steps | hash |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 16 x 16 | 3000 | 16384 | 3114 | 0.003 ms | 0.008 ms | 0.017 ms | 1092 | 1094 | 1892 | 0 | 5 | 35 | 174 | 5bb12fc596468a1b |
| 64 x 64 | 10000 | 16384 | 46784 | 0.051 ms | 0.176 ms | 0.323 ms | 9341 | 9345 | 618 | 0 | 11 | 238 | 40 | c046e03dad0fc8fb |
| 128 x 128 | 50000 | 16384 | 186358 | 0.225 ms | 1.509 ms | 2.511 ms | 16666 | 16666 | 904 | 32430 | 29 | 320 | 213 | 232049df5cbca217 |
| 128 x 128 | 100000 | 16384 | 186358 | 0.243 ms | 2.254 ms | 3.829 ms | 16880 | 16880 | 1806 | 81314 | 48 | 506 | 700 | 9b471ec772aaf648 |
| 128 x 128 | 100000 | 100000 | 186358 | 1.432 ms | 4.380 ms | 6.602 ms | 97761 | 97777 | 1806 | 0 | 48 | 2356 | 118 | 95492fae6a78320b |

```text
hash flow    | 16 blocks, 2,000 cars, 3,000 steps     | 25880efb14ad99bc
hash flow    | 64 blocks, 20,000 cars, 600 steps      | 0cd56a66aa27b943
hash edit    | 32 blocks, 5,000 cars, 2,000 steps     | 55c19164275959e8
hash growth  | 64 blocks, 20,000 steps                | e2d6b8265244ddaf
hash commute | 32 blocks, 10,000 citizens, cap 4,096, 3,000 steps | e428b366f34f2898
```

## city_sim, run 3 of the flow (`cargo run --release -- flow`, 11:40, load average 15 to 21)

### flow: cars that drive crossing to crossing for ever (each asks for a new route on arrival)
| blocks | cars | on the roads | a step: median | p99 | slowest | mean speed | turns a step | arrived (all steps) | cars waiting to enter (most) | hash |
|---|---|---|---|---|---|---|---|---|---|---|
| 64 x 64 | 10000 | 9999 | 0.044 ms | 0.102 ms | 0.171 ms | 7 km/h | 8 | 312 | 4447 | 932cdcc92bca3951 |
| 128 x 128 | 10000 | 10000 | 0.094 ms | 0.221 ms | 0.550 ms | 13 km/h | 17 | 149 | 1563 | 90ab8f96b345f07a |
| 128 x 128 | 50000 | 50000 | 0.322 ms | 0.583 ms | 0.904 ms | 6 km/h | 32 | 369 | 25483 | de5d5fee5d03c5d0 |
| 128 x 128 | 100000 | 99981 | 0.659 ms | 0.863 ms | 1.104 ms | 2 km/h | 23 | 365 | 68694 | 69454279312ad69c |
| 64 x 64 | 50000 | 47994 | 0.272 ms | 0.313 ms | 0.397 ms | 1 km/h | 3 | 264 | 40813 | 3d5d23b88643be86 |

## engine_today (`cargo run --release`, 11:36, load average 3.5)

### the grid builder's roads, at a city's size (cells of 8 m)
| blocks | cells | road entities | load and check | world built | first road field | the same field, kept | a field after a road changes | fields a step can make (E0306 at 200,000 cells) | houses spawned / tried | a spawn tried | a step, still world | entities | state hash |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 16 x 16 | 129 x 129 | 4097 | 10 ms | 0.7 ms | 0.66 ms | 0.0 us | 0.74 ms | 48 | 768 / 20000 | 0.6 us | 0.000 ms | 4866 | 197532dca8bf3594 |
| 32 x 32 | 257 x 257 | 15873 | 34 ms | 1.8 ms | 2.65 ms | 0.0 us | 2.64 ms | 12 | 3065 / 20000 | 0.6 us | 0.000 ms | 18939 | 6fa1d0592129d3ea |
| 64 x 64 | 513 x 513 | 62465 | 131 ms | 7.8 ms | 11.72 ms | 0.0 us | 11.60 ms | 3 | 9809 / 20000 | 0.8 us | 0.000 ms | 72275 | 98d6d5ae34f960dd |

### the open world's traffic (ADR 0040), on a district at a city builder's counts
| blocks | lots (buildings) | lanes | cars | people | load and build | a step: median | slowest of 300 | state hash |
|---|---|---|---|---|---|---|---|---|
| 6 x 5 | 721 | 142 | 120 | 300 | 50 ms | 0.001 ms | 0.002 ms | 49598f7b63ebb343 |
| 40 x 30 | 28646 | 4940 | 10000 | 10000 | 48 ms | 0.098 ms | 0.127 ms | dbf5467185be9047 |
| 40 x 30 | 28646 | 4940 | 20000 | 50000 | 50 ms | 0.262 ms | 0.365 ms | b56495544d0ff978 |
| 96 x 80 | 184221 | 31072 | 20000 | 50000 | 56 ms | 0.214 ms | 0.690 ms | bbd6a93f0a83b64f |

## city_frame (`cargo run --release --offline -- --cpu`, 11:34, load average 4.2 to 5.4)

The CPU reference's frame was measured for the district and overview views in the city's two wider sets
of bands only. A first run at 11:33 (load average 4.3 to 8.5), without the high and overview views and
the widest bands, read 3.31 ms for the first row's GPU frame where this run reads 2.21 (it compiled the
shaders on its first frame: 1,679 ms), and within 0.1 to 1.5 ms of this run elsewhere.

adapter: Apple M5 Pro (Metal)

| city | buildings | view | eye height | bands (m) | chunks | triangles | list, cold (chunks built) | list, warm | first GPU frame (uploads) | GPU frame | GPU memory | CPU chunk memory | CPU reference frame |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 24 x 20 (2.2 x 1.4 km) | 11375 | street | 14 m | open world 90 / 260 / 900 | 378 | 552520 | 12.2 ms (378) | 0.04 ms | 133.8 ms | 2.21 ms | 173 MB | 29 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | street | 14 m | city 200 / 800 / 3,000 | 480 | 1482798 | 30.7 ms (480) | 0.06 ms | 70.4 ms | 3.48 ms | 281 MB | 76 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | street | 14 m | whole city 400 / 1,500 / 12,000 | 480 | 3151340 | 61.6 ms (480) | 0.06 ms | 148.3 ms | 5.03 ms | 472 MB | 161 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | district | 48 m | open world 90 / 260 / 900 | 377 | 531812 | 10.9 ms (377) | 0.04 ms | 38.3 ms | 3.15 ms | 171 MB | 28 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | district | 48 m | city 200 / 800 / 3,000 | 480 | 1555078 | 29.4 ms (480) | 0.06 ms | 77.8 ms | 4.61 ms | 289 MB | 80 MB | 229 ms |
| 24 x 20 (2.2 x 1.4 km) | 11375 | district | 48 m | whole city 400 / 1,500 / 12,000 | 480 | 3149220 | 57.9 ms (480) | 0.06 ms | 143.1 ms | 6.10 ms | 472 MB | 161 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | lowest zoom | 115 m | open world 90 / 260 / 900 | 372 | 542798 | 10.3 ms (372) | 0.04 ms | 39.2 ms | 4.46 ms | 172 MB | 28 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | lowest zoom | 115 m | city 200 / 800 / 3,000 | 480 | 1536414 | 28.1 ms (480) | 0.06 ms | 78.4 ms | 6.05 ms | 287 MB | 79 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | lowest zoom | 115 m | whole city 400 / 1,500 / 12,000 | 480 | 3153770 | 57.4 ms (480) | 0.05 ms | 214.2 ms | 9.64 ms | 472 MB | 161 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | high | 480 m | open world 90 / 260 / 900 | 238 | 479850 | 8.8 ms (238) | 0.03 ms | 35.0 ms | 2.97 ms | 165 MB | 25 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | high | 480 m | city 200 / 800 / 3,000 | 480 | 1260802 | 23.0 ms (480) | 0.06 ms | 66.4 ms | 5.34 ms | 255 MB | 65 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | high | 480 m | whole city 400 / 1,500 / 12,000 | 480 | 2798330 | 54.5 ms (480) | 0.06 ms | 156.7 ms | 7.61 ms | 431 MB | 143 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | overview | 1152 m | open world 90 / 260 / 900 | 11 | 8574 | 0.2 ms (11) | 0.00 ms | 23.9 ms | 2.17 ms | 111 MB | 0 MB | |
| 24 x 20 (2.2 x 1.4 km) | 11375 | overview | 1152 m | city 200 / 800 / 3,000 | 469 | 346446 | 8.8 ms (469) | 0.06 ms | 38.0 ms | 5.71 ms | 150 MB | 18 MB | 114 ms |
| 24 x 20 (2.2 x 1.4 km) | 11375 | overview | 1152 m | whole city 400 / 1,500 / 12,000 | 480 | 558540 | 10.9 ms (480) | 0.05 ms | 44.8 ms | 2.40 ms | 174 MB | 29 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | street | 14 m | open world 90 / 260 / 900 | 438 | 597712 | 11.3 ms (438) | 0.05 ms | 41.7 ms | 2.68 ms | 178 MB | 31 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | street | 14 m | city 200 / 800 / 3,000 | 1920 | 2578434 | 52.2 ms (1920) | 0.24 ms | 134.4 ms | 5.69 ms | 406 MB | 135 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | street | 14 m | whole city 400 / 1,500 / 12,000 | 1920 | 5373474 | 112.8 ms (1920) | 0.25 ms | 300.3 ms | 9.21 ms | 729 MB | 277 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | district | 48 m | open world 90 / 260 / 900 | 437 | 577356 | 11.3 ms (437) | 0.05 ms | 40.8 ms | 5.21 ms | 176 MB | 30 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | district | 48 m | city 200 / 800 / 3,000 | 1920 | 2651272 | 52.6 ms (1920) | 0.24 ms | 131.0 ms | 4.40 ms | 414 MB | 138 MB | 235 ms |
| 48 x 40 (4.4 x 2.9 km) | 45508 | district | 48 m | whole city 400 / 1,500 / 12,000 | 1920 | 5378474 | 101.4 ms (1920) | 0.24 ms | 241.5 ms | 7.18 ms | 730 MB | 277 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | lowest zoom | 115 m | open world 90 / 260 / 900 | 433 | 598530 | 11.3 ms (433) | 0.05 ms | 41.5 ms | 3.15 ms | 179 MB | 31 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | lowest zoom | 115 m | city 200 / 800 / 3,000 | 1920 | 2647776 | 49.9 ms (1920) | 0.24 ms | 133.7 ms | 4.05 ms | 414 MB | 138 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | lowest zoom | 115 m | whole city 400 / 1,500 / 12,000 | 1920 | 5390706 | 98.3 ms (1920) | 0.25 ms | 219.6 ms | 9.83 ms | 731 MB | 278 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | high | 480 m | open world 90 / 260 / 900 | 443 | 633560 | 11.7 ms (443) | 0.05 ms | 43.1 ms | 2.41 ms | 183 MB | 33 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | high | 480 m | city 200 / 800 / 3,000 | 1890 | 2550780 | 48.2 ms (1890) | 0.24 ms | 136.1 ms | 6.82 ms | 403 MB | 133 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | high | 480 m | whole city 400 / 1,500 / 12,000 | 1920 | 5200656 | 94.9 ms (1920) | 0.24 ms | 213.2 ms | 9.00 ms | 709 MB | 268 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | overview | 1152 m | open world 90 / 260 / 900 | 286 | 487648 | 8.9 ms (286) | 0.03 ms | 35.2 ms | 3.33 ms | 166 MB | 25 MB | |
| 48 x 40 (4.4 x 2.9 km) | 45508 | overview | 1152 m | city 200 / 800 / 3,000 | 1390 | 2034818 | 38.0 ms (1390) | 0.18 ms | 102.5 ms | 4.29 ms | 344 MB | 106 MB | 188 ms |
| 48 x 40 (4.4 x 2.9 km) | 45508 | overview | 1152 m | whole city 400 / 1,500 / 12,000 | 1920 | 4129224 | 75.4 ms (1920) | 0.24 ms | 186.2 ms | 6.60 ms | 585 MB | 213 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | street | 14 m | open world 90 / 260 / 900 | 438 | 596806 | 11.2 ms (438) | 0.05 ms | 43.8 ms | 2.01 ms | 178 MB | 31 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | street | 14 m | city 200 / 800 / 3,000 | 4423 | 4380816 | 91.4 ms (4423) | 0.62 ms | 251.3 ms | 5.02 ms | 612 MB | 231 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | street | 14 m | whole city 400 / 1,500 / 12,000 | 7680 | 9582452 | 207.2 ms (7680) | 1.14 ms | 586.1 ms | 9.89 ms | 1211 MB | 501 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | district | 48 m | open world 90 / 260 / 900 | 437 | 576240 | 11.5 ms (437) | 0.05 ms | 44.5 ms | 3.54 ms | 176 MB | 30 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | district | 48 m | city 200 / 800 / 3,000 | 4422 | 4453594 | 88.5 ms (4422) | 0.66 ms | 221.4 ms | 6.79 ms | 621 MB | 235 MB | 248 ms |
| 96 x 80 (8.7 x 5.7 km) | 181848 | district | 48 m | whole city 400 / 1,500 / 12,000 | 7680 | 9584062 | 184.1 ms (7680) | 1.13 ms | 472.4 ms | 10.81 ms | 1211 MB | 502 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | lowest zoom | 115 m | open world 90 / 260 / 900 | 433 | 594808 | 11.3 ms (433) | 0.05 ms | 44.1 ms | 3.45 ms | 178 MB | 31 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | lowest zoom | 115 m | city 200 / 800 / 3,000 | 4422 | 4452318 | 86.4 ms (4422) | 0.63 ms | 227.0 ms | 5.82 ms | 621 MB | 234 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | lowest zoom | 115 m | whole city 400 / 1,500 / 12,000 | 7680 | 9588116 | 184.0 ms (7680) | 1.12 ms | 441.6 ms | 11.71 ms | 1212 MB | 502 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | high | 480 m | open world 90 / 260 / 900 | 443 | 628154 | 11.8 ms (443) | 0.05 ms | 43.0 ms | 2.05 ms | 182 MB | 33 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | high | 480 m | city 200 / 800 / 3,000 | 4336 | 4308736 | 83.7 ms (4336) | 0.61 ms | 218.5 ms | 7.06 ms | 604 MB | 227 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | high | 480 m | whole city 400 / 1,500 / 12,000 | 7680 | 9554828 | 181.6 ms (7680) | 1.12 ms | 432.4 ms | 12.72 ms | 1208 MB | 500 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | overview | 1152 m | open world 90 / 260 / 900 | 439 | 607686 | 11.4 ms (439) | 0.05 ms | 39.9 ms | 1.62 ms | 180 MB | 32 MB | |
| 96 x 80 (8.7 x 5.7 km) | 181848 | overview | 1152 m | city 200 / 800 / 3,000 | 3902 | 4050560 | 78.0 ms (3902) | 0.53 ms | 203.0 ms | 6.90 ms | 575 MB | 213 MB | 209 ms |
| 96 x 80 (8.7 x 5.7 km) | 181848 | overview | 1152 m | whole city 400 / 1,500 / 12,000 | 7680 | 9626742 | 182.6 ms (7680) | 1.12 ms | 435.8 ms | 14.93 ms | 1216 MB | 504 MB | |
