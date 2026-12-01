// .NET cache-adapter benchmark for the pilot profile (issue #872).
//
// Parameters are the issue's own: 10,000 keys, 80% reads / 20% writes, 1 KiB and
// 16 KiB values, 300-second TTL, 32 connections, 1 and 16 in-flight operations
// per connection, TLS with persistence disabled, a five-minute warm-up and three
// fifteen-minute measured runs per configuration.
//
// Every connection is its own ConnectionMultiplexer (so "32 connections" is
// literally 32 physical connections) driving a
// Microsoft.Extensions.Caching.StackExchangeRedis adapter, the same library the
// conformance harness exercises. Latency is sampled per operation into fixed
// microsecond buckets; the run reports throughput, p50/p95/p99/p999, hit rate,
// errors, process RSS and cgroup memory.

using System.Diagnostics;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text.Json;
using Microsoft.Extensions.Caching.Distributed;
using Microsoft.Extensions.Caching.StackExchangeRedis;
using Microsoft.Extensions.Options;
using StackExchange.Redis;

namespace PilotChecks;

internal sealed record BenchmarkOptions(
    string Label,
    string Server,
    int Connections,
    int Inflight,
    int Keys,
    int ValueBytes,
    double ReadRatio,
    TimeSpan Ttl,
    TimeSpan Warmup,
    TimeSpan Run,
    int Runs,
    string? TlsFingerprint,
    string? Output);

internal sealed class LatencyHistogram
{
    // 8 us buckets up to 512 us (the interesting range for a local cache), then
    // powers of two, so percentiles are not reported as coarse as 1 ms.
    private const int LinearBuckets = 64;
    private const long LinearStepMicros = 8;
    private const int Buckets = LinearBuckets + 24;
    private readonly long[] _counts = new long[Buckets];
    private long _total;

    public static long BucketUpperMicros(int bucket)
    {
        if (bucket < LinearBuckets)
        {
            return (bucket + 1) * LinearStepMicros;
        }
        return (LinearStepMicros * LinearBuckets) << (bucket - LinearBuckets + 1);
    }

    public void Record(long micros)
    {
        int bucket;
        if (micros <= LinearBuckets * LinearStepMicros)
        {
            bucket = (int)((micros - 1) / LinearStepMicros);
        }
        else
        {
            long value = micros;
            bucket = LinearBuckets;
            while (bucket < Buckets - 1 && BucketUpperMicros(bucket) < value)
            {
                bucket++;
            }
        }
        Interlocked.Increment(ref _counts[bucket]);
        Interlocked.Increment(ref _total);
    }

    public long Total => Interlocked.Read(ref _total);

    public long PercentileMicros(double percentile)
    {
        long target = (long)Math.Ceiling(Total * percentile / 100.0);
        long seen = 0;
        for (int bucket = 0; bucket < Buckets; bucket++)
        {
            seen += Interlocked.Read(ref _counts[bucket]);
            if (seen >= target)
            {
                return BucketUpperMicros(bucket);
            }
        }
        return BucketUpperMicros(Buckets - 1);
    }
}

internal sealed record RunResult(
    int Run,
    double Seconds,
    long Operations,
    double OperationsPerSecond,
    long Errors,
    double HitRate,
    long P50Micros,
    long P95Micros,
    long P99Micros,
    long P999Micros,
    long RssBytes,
    long CgroupBytes);

internal static class Benchmark
{
    public static async Task<int> RunAsync(BenchmarkOptions options)
    {
        ConfigurationOptions configuration = new()
        {
            EndPoints = { options.Server },
            AbortOnConnectFail = true,
            ConnectTimeout = 5000,
            SyncTimeout = 5000,
            ConnectRetry = 3,
        };
        if (options.TlsFingerprint is not null)
        {
            configuration.Ssl = true;
            configuration.SslHost = "localhost";
            string expected = options.TlsFingerprint.Replace(":", "").ToLowerInvariant();
            configuration.CertificateValidation += (_, certificate, _, _) =>
            {
                if (certificate is null)
                {
                    return false;
                }
                string actual = Convert.ToHexString(certificate.GetCertHash(HashAlgorithmName.SHA256))
                    .ToLowerInvariant();
                return actual == expected;
            };
        }

        IConnectionMultiplexer[] clients = new IConnectionMultiplexer[options.Connections];
        IDatabase[] databases = new IDatabase[options.Connections];
        IDistributedCache[] caches = new IDistributedCache[options.Connections];
        for (int index = 0; index < options.Connections; index++)
        {
            IConnectionMultiplexer client = await ConnectionMultiplexer.ConnectAsync(configuration);
            clients[index] = client;
            databases[index] = client.GetDatabase();
            RedisCacheOptions cacheOptions = new()
            {
                ConnectionMultiplexerFactory = () => Task.FromResult(client),
                InstanceName = "pilotbench:",
            };
            caches[index] = new RedisCache(new OptionsWrapper<RedisCacheOptions>(cacheOptions));
        }

        byte[] payload = new byte[options.ValueBytes];
        Random.Shared.NextBytes(payload);
        string[] keys = Enumerable.Range(0, options.Keys).Select(index => $"k:{index}").ToArray();
        // Seed so reads are not all misses; the adapter stores entries as hashes.
        for (int index = 0; index < keys.Length; index++)
        {
            await caches[index % caches.Length].SetAsync(
                keys[index],
                payload,
                new DistributedCacheEntryOptions { AbsoluteExpirationRelativeToNow = options.Ttl });
        }

        List<RunResult> results = new();
        try
        {
            Console.Error.WriteLine(
                $"warm-up {options.Warmup.TotalSeconds:F0}s, then {options.Runs} runs of "
                + $"{options.Run.TotalSeconds:F0}s ({options.Label}, {options.Connections} connections, "
                + $"inflight {options.Inflight}, {options.ValueBytes} B values)");
            await Drive(options, caches, keys, payload, options.Warmup, new LatencyHistogram());
            for (int run = 1; run <= options.Runs; run++)
            {
                LatencyHistogram histogram = new();
                (long hits, long misses, long errors, double seconds) = await Drive(
                    options, caches, keys, payload, options.Run, histogram);
                RunResult result = new(
                    run,
                    seconds,
                    histogram.Total,
                    histogram.Total / seconds,
                    errors,
                    hits + misses == 0 ? 0 : (double)hits / (hits + misses),
                    histogram.PercentileMicros(50),
                    histogram.PercentileMicros(95),
                    histogram.PercentileMicros(99),
                    histogram.PercentileMicros(99.9),
                    ReadRss(),
                    ReadCgroup());
                results.Add(result);
                Console.Error.WriteLine(
                    $"run {run}: {result.OperationsPerSecond:F0} ops/s, p99 {result.P99Micros} us, "
                    + $"errors {result.Errors}, hit rate {result.HitRate:P1}");
            }
        }
        finally
        {
            foreach (IConnectionMultiplexer client in clients)
            {
                client.Dispose();
            }
        }

        bool clean = results.All(result => result.Errors == 0);
        string json = JsonSerializer.Serialize(
            new
            {
                label = options.Label,
                server = options.Server,
                tls = options.TlsFingerprint is not null,
                connections = options.Connections,
                inflight = options.Inflight,
                keys = options.Keys,
                value_bytes = options.ValueBytes,
                read_ratio = options.ReadRatio,
                ttl_seconds = options.Ttl.TotalSeconds,
                warmup_seconds = options.Warmup.TotalSeconds,
                run_seconds = options.Run.TotalSeconds,
                clean,
                runs = results.Select(result => new
                {
                    run = result.Run,
                    seconds = result.Seconds,
                    operations = result.Operations,
                    operations_per_second = result.OperationsPerSecond,
                    errors = result.Errors,
                    hit_rate = result.HitRate,
                    p50_us = result.P50Micros,
                    p95_us = result.P95Micros,
                    p99_us = result.P99Micros,
                    p999_us = result.P999Micros,
                    rss_bytes = result.RssBytes,
                    cgroup_bytes = result.CgroupBytes,
                }),
            },
            new JsonSerializerOptions { WriteIndented = true });
        if (options.Output is not null)
        {
            File.WriteAllText(options.Output, json + Environment.NewLine);
        }
        Console.WriteLine(json);
        return clean ? 0 : 1;
    }

    private static async Task<(long Hits, long Misses, long Errors, double Seconds)> Drive(
        BenchmarkOptions options,
        IDistributedCache[] caches,
        string[] keys,
        byte[] payload,
        TimeSpan duration,
        LatencyHistogram histogram)
    {
        long hits = 0;
        long misses = 0;
        long errors = 0;
        Stopwatch elapsed = Stopwatch.StartNew();
        using CancellationTokenSource stop = new(duration);
        Task[] workers = new Task[caches.Length];
        for (int index = 0; index < caches.Length; index++)
        {
            IDistributedCache cache = caches[index];
            workers[index] = Task.Run(async () =>
            {
                using SemaphoreSlim inflight = new(options.Inflight);
                List<Task> pending = new(options.Inflight);
                while (!stop.IsCancellationRequested)
                {
                    await inflight.WaitAsync();
                    pending.Add(Task.Run(async () =>
                    {
                        try
                        {
                            string key = keys[Random.Shared.Next(keys.Length)];
                            long start = Stopwatch.GetTimestamp();
                            try
                            {
                                if (Random.Shared.NextDouble() < options.ReadRatio)
                                {
                                    byte[]? value = await cache.GetAsync(key, stop.Token);
                                    if (value is null)
                                    {
                                        Interlocked.Increment(ref misses);
                                    }
                                    else
                                    {
                                        Interlocked.Increment(ref hits);
                                    }
                                }
                                else
                                {
                                    await cache.SetAsync(
                                        key,
                                        payload,
                                        new DistributedCacheEntryOptions
                                        {
                                            AbsoluteExpirationRelativeToNow = options.Ttl,
                                        },
                                        stop.Token);
                                }
                            }
                            catch (OperationCanceledException)
                            {
                                return;
                            }
                            catch
                            {
                                Interlocked.Increment(ref errors);
                                return;
                            }
                            long micros = (long)Stopwatch.GetElapsedTime(start).TotalMicroseconds;
                            if (micros <= 0)
                            {
                                micros = 1;
                            }
                            histogram.Record(micros);
                        }
                        finally
                        {
                            inflight.Release();
                        }
                    }));
                    if (pending.Count >= options.Inflight)
                    {
                        Task finished = await Task.WhenAny(pending);
                        pending.Remove(finished);
                    }
                }
                try
                {
                    await Task.WhenAll(pending);
                }
                catch
                {
                    // Counted per operation above.
                }
            });
        }
        await Task.WhenAll(workers);
        elapsed.Stop();
        return (hits, misses, errors, elapsed.Elapsed.TotalSeconds);
    }

    private static long ReadRss()
    {
        try
        {
            foreach (string line in File.ReadLines("/proc/self/status"))
            {
                if (line.StartsWith("VmRSS:", StringComparison.Ordinal))
                {
                    string[] parts = line.Split(' ', StringSplitOptions.RemoveEmptyEntries);
                    return long.Parse(parts[1]) * 1024;
                }
            }
        }
        catch (IOException)
        {
        }
        return 0;
    }

    private static long ReadCgroup()
    {
        foreach (string path in new[]
                 {
                     "/sys/fs/cgroup/memory.current",
                     "/sys/fs/cgroup/memory/memory.usage_in_bytes",
                 })
        {
            try
            {
                return long.Parse(File.ReadAllText(path).Trim());
            }
            catch (Exception error) when (error is IOException or FormatException)
            {
            }
        }
        return 0;
    }
}
