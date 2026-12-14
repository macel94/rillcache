# PR Valkey performance gate

**PASS: 20/20 conditions strictly faster than Valkey.**

Gate: Rillcache median throughput must strictly exceed Valkey in EVERY condition; ties fail. No aggregate score or docs-only exemption. Three alternating native repetitions, default server modes, eight clients, 1024 cyclic keys, 64-byte values, 1000 warmups/client; 100k requests at pipeline 1 and 1m at pipeline 16. The frozen Rust client validates every reply.

p99 is whole-pipeline-batch completion, not per-request p99. CPU windows bracket request timers; tick quantization and matched-thread coverage remain in raw evidence. Inherited Rillcache can use multiple CPUs; equal-one-CPU servers use separate client CPUs. Shared-runner noise can block a PR; this is a scoped merge policy, not statistical certainty or a universal Valkey/production claim.

| Budget | Pipeline | Workload | Rillcache cmd/s [min–max] | Valkey cmd/s [min–max] | Rate lead | Batch p99 µs R/V | CPU µs/cmd R/V | Gate |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |
| inherited | 1 | ping | 70254 [69795–70761] | 62079 [61907–62136] | +13.2% | 138.8/171.8 | 14.30/16.10 | PASS |
| inherited | 1 | set | 66318 [64988–66704] | 59422 [59146–59663] | +11.6% | 148.8/181.8 | 15.10/16.70 | PASS |
| inherited | 1 | get | 67839 [66959–68339] | 60686 [60540–60817] | +11.8% | 146.1/177.5 | 14.80/16.50 | PASS |
| inherited | 1 | set-nx-existing | 67873 [67433–68024] | 60374 [60373–60567] | +12.4% | 144.9/179.5 | 14.70/16.50 | PASS |
| inherited | 1 | set-xx-existing | 65638 [64673–66648] | 59376 [59270–59483] | +10.5% | 151.1/182.8 | 15.30/16.80 | PASS |
| inherited | 16 | ping | 1035192 [1033430–1046349] | 763604 [762166–765013] | +35.6% | 150.9/240.4 | 0.97/1.31 | PASS |
| inherited | 16 | set | 765151 [756791–773922] | 553001 [552627–559876] | +38.4% | 199.8/347.9 | 1.30/1.81 | PASS |
| inherited | 16 | get | 883389 [872305–897339] | 632388 [630388–633314] | +39.7% | 176.2/296.6 | 1.13/1.58 | PASS |
| inherited | 16 | set-nx-existing | 856486 [854164–857267] | 611025 [608160–616312] | +40.2% | 181.2/311.4 | 1.17/1.62 | PASS |
| inherited | 16 | set-xx-existing | 757910 [755853–775201] | 539733 [539639–542041] | +40.4% | 200.2/356.0 | 1.32/1.85 | PASS |
| one-cpu | 1 | ping | 69903 [69604–70677] | 62120 [62032–62164] | +12.5% | 140.7/171.4 | 14.30/16.10 | PASS |
| one-cpu | 1 | set | 65513 [65192–66243] | 59414 [59316–59440] | +10.3% | 150.6/181.7 | 15.30/16.80 | PASS |
| one-cpu | 1 | get | 66362 [65796–67304] | 60410 [60042–60578] | +9.9% | 159.2/178.1 | 15.10/16.60 | PASS |
| one-cpu | 1 | set-nx-existing | 66369 [63723–66697] | 60237 [60228–60355] | +10.2% | 149.8/178.4 | 15.10/16.60 | PASS |
| one-cpu | 1 | set-xx-existing | 66268 [66258–66454] | 59194 [59021–59248] | +11.9% | 149.6/182.6 | 15.10/16.80 | PASS |
| one-cpu | 16 | ping | 1041616 [1027669–1041907] | 769674 [767213–770722] | +35.3% | 151.6/239.2 | 0.96/1.30 | PASS |
| one-cpu | 16 | set | 760098 [755216–781641] | 557645 [548227–558816] | +36.3% | 198.9/345.3 | 1.31/1.80 | PASS |
| one-cpu | 16 | get | 882224 [866010–884571] | 630398 [629997–633246] | +39.9% | 175.9/298.7 | 1.14/1.59 | PASS |
| one-cpu | 16 | set-nx-existing | 857427 [837375–864890] | 612362 [606592–613327] | +40.0% | 182.9/310.3 | 1.17/1.63 | PASS |
| one-cpu | 16 | set-xx-existing | 757300 [753248–765395] | 543544 [539018–545925] | +39.3% | 200.4/354.3 | 1.32/1.84 | PASS |
