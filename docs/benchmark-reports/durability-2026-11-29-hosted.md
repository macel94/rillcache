| Policy | Throughput median req/s | vs AOF-off | batch p99 median us | PING p99 before ms | PING p99 during rewrite ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| baseline | 220896.77 | 1.000 | 51.574 | 0.604 | 0.538 |
| no | 30565.74 | 0.138 | 317.185 | 0.513 | 0.474 |
| everysec | 30317.35 | 0.137 | 318.636 | 0.527 | 0.501 |
| always | 7609.97 | 0.034 | 1227.559 | 0.575 | 0.594 |
