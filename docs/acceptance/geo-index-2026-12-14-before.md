# GEOSEARCH scan-cost measurement

Server: `target/release/rillcache`. Repetitions: 10. Deterministic grid members.

| Members | Shape | Median ms | Max ms | Matches | RSS bytes |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1000 | radius-small-count10 | 0.22 | 8.45 | 0 | 5918720 |
| 1000 | radius-all-count10 | 0.80 | 4.30 | 10 | 5918720 |
| 1000 | radius-all-full | 2.79 | 4.53 | 1000 | 5918720 |
| 1000 | box-all-count10 | 1.01 | 3.41 | 10 | 5918720 |
| 1000 | polygon-all-count10 | 0.96 | 6.08 | 10 | 5918720 |
| 1000 | legacy-radius-count10 | 1.42 | 3.65 | 10 | 5918720 |
| 10000 | radius-small-count10 | 1.29 | 1.78 | 0 | 7819264 |
| 10000 | radius-all-count10 | 6.85 | 13.53 | 10 | 7819264 |
| 10000 | radius-all-full | 28.40 | 82.09 | 10000 | 7819264 |
| 10000 | box-all-count10 | 5.04 | 11.71 | 10 | 7819264 |
| 10000 | polygon-all-count10 | 5.74 | 7.19 | 10 | 7819264 |
| 10000 | legacy-radius-count10 | 5.40 | 11.50 | 10 | 7819264 |
| 100000 | radius-small-count10 | 11.58 | 22.00 | 1 | 28065792 |
| 100000 | radius-all-count10 | 70.10 | 151.09 | 10 | 28065792 |
| 100000 | radius-all-full | 325.54 | 452.10 | 100000 | 28065792 |
| 100000 | box-all-count10 | 80.66 | 152.30 | 10 | 28065792 |
| 100000 | polygon-all-count10 | 66.26 | 72.11 | 10 | 28065792 |
| 100000 | legacy-radius-count10 | 63.95 | 78.02 | 10 | 28065792 |
