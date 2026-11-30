| Policy | Throughput median req/s | vs AOF-off | batch p99 median us | PING p99 before ms | PING p99 during rewrite ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| baseline | 224061.08 | 1.000 | 49.362 | 0.451 | 0.512 |
| no | 139745.35 | 0.624 | 75.217 | 0.474 | 0.518 |
| everysec | 139501.68 | 0.623 | 75.1 | 0.441 | 0.532 |
| always | 9686.58 | 0.043 | 972.167 | 0.476 | 0.514 |
