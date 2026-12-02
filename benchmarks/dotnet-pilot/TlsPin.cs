// Shared TLS configuration for the pilot harnesses (issue #872).
//
// The pilot profile requires TLS, and the fixture chain is disposable test
// material, so the client pins the served certificate by SHA-256 fingerprint
// instead of trusting a permissive callback or the system store.
using System.Security.Cryptography;
using StackExchange.Redis;

namespace PilotChecks;

internal static class TlsPin
{
    public static void Apply(ConfigurationOptions configuration, string? fingerprint)
    {
        if (fingerprint is null)
        {
            return;
        }
        configuration.Ssl = true;
        configuration.SslHost = "localhost";
        string expected = fingerprint.Replace(":", "").ToLowerInvariant();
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
}
