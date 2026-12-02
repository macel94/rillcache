// Client-conformance checks for the pilot profile (issue #872).
//
// Both required libraries are exercised end to end against a real server:
// StackExchange.Redis directly, and Microsoft.Extensions.Caching.StackExchangeRedis
// as the hash-backed distributed cache adapter. Every check reports a name, a
// pass/fail flag and the observed detail, and the run fails if any check fails.
//
// Usage: dotnet run --project benchmarks/dotnet-pilot -- --server 127.0.0.1:6379 --label rillcache

using System.Text.Json;
using Microsoft.Extensions.Caching.Distributed;
using Microsoft.Extensions.Caching.StackExchangeRedis;
using Microsoft.Extensions.Logging.Abstractions;
using Microsoft.Extensions.Options;
using PilotChecks;
using StackExchange.Redis;

internal sealed record CheckResult(string Name, bool Passed, string Detail);

internal static class Program
{
    private static readonly List<CheckResult> Results = new();

    private static async Task<int> Main(string[] args)
    {
        if (args.Contains("--benchmark"))
        {
            return await BenchmarkMode(args);
        }
        string server = "127.0.0.1:6379";
        string label = "rillcache";
        string? fingerprint = null;
        for (int index = 0; index < args.Length; index++)
        {
            switch (args[index])
            {
                case "--server":
                    server = args[++index];
                    break;
                case "--label":
                    label = args[++index];
                    break;
                case "--tls-cert-fingerprint":
                    fingerprint = args[++index];
                    break;
                default:
                    Console.Error.WriteLine($"unknown argument {args[index]}");
                    return 2;
            }
        }

        ConfigurationOptions options = new()
        {
            EndPoints = { server },
            ConnectTimeout = 5000,
            SyncTimeout = 5000,
            AbortOnConnectFail = true,
        };
        TlsPin.Apply(options, fingerprint);
        using ConnectionMultiplexer client = await ConnectionMultiplexer.ConnectAsync(options);
        IDatabase db = client.GetDatabase();

        await Check("ping", async () =>
        {
            RedisResult reply = await db.ExecuteAsync("PING");
            return ((string?)reply) == "PONG";
        });

        await Check("binary_value_roundtrip", async () =>
        {
            byte[] binary = { 0x00, 0x01, 0xff, 0x7f, 0x80, 0x00 };
            if (!await db.StringSetAsync("pilot:binary", binary))
            {
                return Detail(false, "SET was not acknowledged");
            }
            byte[]? observed = await db.StringGetAsync("pilot:binary");
            if (observed is null)
            {
                return Detail(false, "GET returned null for a binary value");
            }
            return Detail(
                observed.SequenceEqual(binary),
                $"expected {Convert.ToHexString(binary)} observed {Convert.ToHexString(observed)}");
        });

        await Check("empty_value_distinct_from_missing", async () =>
        {
            if (!await db.StringSetAsync("pilot:empty", ""))
            {
                return Detail(false, "SET of the empty value was not acknowledged");
            }
            // StackExchange.Redis maps an empty bulk string to HasValue=false,
            // the same shape it uses for a missing key, so application code must
            // tell them apart with EXISTS/STRLEN. The server side is asserted
            // through those commands and the client mapping is recorded.
            RedisValue empty = await db.StringGetAsync("pilot:empty");
            RedisValue missing = await db.StringGetAsync("pilot:missing");
            bool emptyExists = await db.KeyExistsAsync("pilot:empty");
            bool missingExists = await db.KeyExistsAsync("pilot:missing");
            long emptyLength = (long)await db.ExecuteAsync("STRLEN", "pilot:empty");
            return Detail(
                emptyExists && !missingExists && emptyLength == 0,
                $"server: EXISTS(empty)={emptyExists} STRLEN(empty)={emptyLength} EXISTS(missing)={missingExists}; "
                + $"StackExchange.Redis maps empty GET to HasValue={empty.HasValue} and missing GET to HasValue={missing.HasValue}");
        });

        await Check("hash_operations", async () =>
        {
            HashEntry[] entries =
            {
                new("field:a", "one"),
                new("field:b", "two"),
            };
            await db.HashSetAsync("pilot:hash", entries);
            RedisValue single = await db.HashGetAsync("pilot:hash", "field:a");
            HashEntry[] all = await db.HashGetAllAsync("pilot:hash");
            long length = await db.HashLengthAsync("pilot:hash");
            return single == "one" && all.Length == 2 && length == 2;
        });

        await Check("tool_hashes_and_sets", async () =>
        {
            await db.SetAddAsync("pilot:set", new RedisValue[] { "a", "b", "a" });
            long size = await db.SetLengthAsync("pilot:set");
            await db.SortedSetAddAsync("pilot:zset", "member", 4.5);
            double? score = await db.SortedSetScoreAsync("pilot:zset", "member");
            return size == 2 && Math.Abs((score ?? 0) - 4.5) < 1e-9;
        });

        await Check("pipeline_order", async () =>
        {
            IBatch batch = db.CreateBatch();
            List<Task<bool>> writes = new();
            for (int index = 0; index < 64; index++)
            {
                writes.Add(batch.StringSetAsync($"pilot:batch:{index}", index));
            }
            batch.Execute();
            if (!(await Task.WhenAll(writes)).All(ok => ok))
            {
                return false;
            }
            for (int index = 0; index < 64; index++)
            {
                int observed = (int)await db.StringGetAsync($"pilot:batch:{index}");
                if (observed != index)
                {
                    return false;
                }
            }
            return true;
        });

        await Check("ttl_expiry", async () =>
        {
            await db.StringSetAsync("pilot:ttl", "value", TimeSpan.FromMilliseconds(300));
            RedisValue immediate = await db.StringGetAsync("pilot:ttl");
            await Task.Delay(600);
            RedisValue after = await db.StringGetAsync("pilot:ttl");
            return immediate.HasValue && !after.HasValue;
        });

        // The Microsoft adapter converts TTLs to whole-second EXPIREAT/EXPIRE
        // values, so a sub-second duration can live up to a second longer than
        // requested. The checks therefore use 1.2s entries and wait past that
        // rounding instead of asserting sub-second precision the adapter does not
        // promise. The harness records the rounding as a documented difference.
        RedisCache cache = CreateCache(client);
        await Check("cache_adapter_absolute_expiry", async () =>
        {
            byte[] payload = new byte[] { 0xde, 0xad, 0x00, 0xbe, 0xef };
            await cache.SetAsync(
                "pilot:adapter:absolute",
                payload,
                new DistributedCacheEntryOptions
                {
                    AbsoluteExpirationRelativeToNow = TimeSpan.FromMilliseconds(1200),
                });
            byte[]? immediate = await cache.GetAsync("pilot:adapter:absolute");
            await Task.Delay(2400);
            byte[]? after = await cache.GetAsync("pilot:adapter:absolute");
            return immediate is not null
                && immediate.SequenceEqual(payload)
                && after is null;
        });

        await Check("cache_adapter_sliding_expiry", async () =>
        {
            await cache.SetAsync(
                "pilot:adapter:sliding",
                new byte[] { 1, 2, 3 },
                new DistributedCacheEntryOptions
                {
                    SlidingExpiration = TimeSpan.FromMilliseconds(1200),
                });
            await Task.Delay(800);
            byte[]? refreshed = await cache.GetAsync("pilot:adapter:sliding");
            await Task.Delay(900);
            byte[]? slid = await cache.GetAsync("pilot:adapter:sliding");
            await Task.Delay(2600);
            byte[]? expired = await cache.GetAsync("pilot:adapter:sliding");
            return refreshed is not null && slid is not null && expired is null;
        });

        bool passed = Results.All(result => result.Passed);
        Console.WriteLine(
            JsonSerializer.Serialize(
                new
                {
                    label,
                    server,
                    library = "StackExchange.Redis + Microsoft.Extensions.Caching.StackExchangeRedis",
                    passed,
                    checks = Results,
                },
                new JsonSerializerOptions { WriteIndented = true }));
        return passed ? 0 : 1;
    }

    private static RedisCache CreateCache(ConnectionMultiplexer client)
    {
        RedisCacheOptions options = new()
        {
            ConnectionMultiplexerFactory = () =>
                Task.FromResult<IConnectionMultiplexer>(client),
            InstanceName = "pilot:",
        };
        return new RedisCache(new OptionsWrapper<RedisCacheOptions>(options));
    }

    private static async Task<int> BenchmarkMode(string[] args)
    {
        string label = "rillcache";
        string server = "127.0.0.1:6379";
        int connections = 32;
        int inflight = 1;
        int keys = 10_000;
        int valueBytes = 1024;
        double readRatio = 0.8;
        double ttlSeconds = 300;
        double warmupSeconds = 300;
        double runSeconds = 900;
        int runs = 3;
        string? fingerprint = null;
        string? output = null;
        int? serverPid = null;
        for (int index = 0; index < args.Length; index++)
        {
            string? next = index + 1 < args.Length ? args[index + 1] : null;
            switch (args[index])
            {
                case "--benchmark":
                    break;
                case "--label":
                    label = next!;
                    index++;
                    break;
                case "--server":
                    server = next!;
                    index++;
                    break;
                case "--connections":
                    connections = int.Parse(next!);
                    index++;
                    break;
                case "--inflight":
                    inflight = int.Parse(next!);
                    index++;
                    break;
                case "--keys":
                    keys = int.Parse(next!);
                    index++;
                    break;
                case "--value-bytes":
                    valueBytes = int.Parse(next!);
                    index++;
                    break;
                case "--read-ratio":
                    readRatio = double.Parse(next!, System.Globalization.CultureInfo.InvariantCulture);
                    index++;
                    break;
                case "--ttl-seconds":
                    ttlSeconds = double.Parse(next!, System.Globalization.CultureInfo.InvariantCulture);
                    index++;
                    break;
                case "--warmup-seconds":
                    warmupSeconds = double.Parse(next!, System.Globalization.CultureInfo.InvariantCulture);
                    index++;
                    break;
                case "--run-seconds":
                    runSeconds = double.Parse(next!, System.Globalization.CultureInfo.InvariantCulture);
                    index++;
                    break;
                case "--runs":
                    runs = int.Parse(next!);
                    index++;
                    break;
                case "--tls-cert-fingerprint":
                    fingerprint = next!;
                    index++;
                    break;
                case "--server-pid":
                    if (!int.TryParse(next, out int pid) || pid <= 0)
                    {
                        Console.Error.WriteLine("--server-pid requires a positive Linux process ID");
                        return 2;
                    }
                    serverPid = pid;
                    index++;
                    break;
                case "--out":
                    output = next!;
                    index++;
                    break;
                default:
                    Console.Error.WriteLine($"unknown benchmark argument {args[index]}");
                    return 2;
            }
        }
        BenchmarkOptions options = new(
            label,
            server,
            connections,
            inflight,
            keys,
            valueBytes,
            readRatio,
            TimeSpan.FromSeconds(ttlSeconds),
            TimeSpan.FromSeconds(warmupSeconds),
            TimeSpan.FromSeconds(runSeconds),
            runs,
            fingerprint,
            output,
            serverPid);
        return await Benchmark.RunAsync(options);
    }

    private static bool Detail(bool passed, string detail)
    {
        LastDetail = detail;
        return passed;
    }

    [ThreadStatic]
    private static string? LastDetail;

    private static async Task Check(string name, Func<Task<bool>> body)
    {
        LastDetail = null;
        try
        {
            bool passed = await body();
            Results.Add(
                new CheckResult(
                    name,
                    passed,
                    LastDetail ?? (passed ? "ok" : "observation mismatch")));
        }
        catch (Exception error)
        {
            Results.Add(new CheckResult(name, false, error.GetType().Name + ": " + error.Message));
        }
    }
}
