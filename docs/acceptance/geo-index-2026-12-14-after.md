# GEOSEARCH scan-cost measurement

Server: `target/release/rillcache`. Repetitions: 10. Deterministic grid members.

| Members | Shape | Median ms | Max ms | Matches | RSS bytes |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1000 | radius-small-count10 | 0.52 | 3.44 | 0 | 6070272 |
| 1000 | radius-all-count10 | 0.28 | 0.88 | 10 | 6070272 |
| 1000 | radius-all-full | 3.90 | 7.24 | 1000 | 6070272 |
| 1000 | box-all-count10 | 0.45 | 1.40 | 10 | 6070272 |
| 1000 | polygon-all-count10 | 0.35 | 0.57 | 10 | 6070272 |
| 1000 | legacy-radius-count10 | 0.43 | 8.35 | 10 | 6070272 |
| 10000 | radius-small-count10 | 0.25 | 2.75 | 0 | 8699904 |
| 10000 | radius-all-count10 | 1.29 | 1.68 | 10 | 8699904 |
| 10000 | radius-all-full | 30.47 | 32.91 | 10000 | 8699904 |
| 10000 | box-all-count10 | 2.86 | 24.58 | 10 | 8699904 |
| 10000 | polygon-all-count10 | 1.71 | 3.07 | 10 | 8699904 |
| 10000 | legacy-radius-count10 | 2.72 | 11.76 | 10 | 8699904 |
| 100000 | radius-small-count10 | 0.11 | 27.65 | 1 | 32137216 |
| 100000 | radius-all-count10 | 14.22 | 18.05 | 10 | 32137216 |
| 100000 | radius-all-full | 302.01 | 359.94 | 100000 | 32137216 |
| 100000 | box-all-count10 | 20.17 | 30.90 | 10 | 32137216 |
| 100000 | polygon-all-count10 | 11.89 | 17.50 | 10 | 32137216 |
| 100000 | legacy-radius-count10 | 11.00 | 29.35 | 10 | 32137216 |
