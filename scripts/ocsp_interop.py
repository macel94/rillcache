#!/usr/bin/env python3
"""Exercise native TLS startup and PING with OpenSSL-issued synthetic OCSP."""

import argparse
import pathlib
import re
import socket
import ssl
import subprocess
import tempfile
import time

FIXTURES = pathlib.Path(__file__).resolve().parents[1] / "tests/fixtures/tls"
LISTENING = re.compile(r"TLS 1\.3 listening on 127\.0\.0\.1:(\d+)")


def openssl(*args):
    return subprocess.check_output(["openssl", *map(str, args)], text=True, timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=pathlib.Path)
    args = parser.parse_args()
    issuer = FIXTURES / "ca.crt"
    leaf = FIXTURES / "server.crt"
    with tempfile.TemporaryDirectory(prefix="rillcache-ocsp-interop-") as work:
        work = pathlib.Path(work)
        chain = work / "chain.pem"
        chain.write_bytes(leaf.read_bytes() + issuer.read_bytes())
        index = work / "index"
        response = work / "response.der"
        command = [str(args.binary.resolve()), "--bind", "127.0.0.1:0", "--tls-bind", "127.0.0.1:0",
                   "--tls-cert-file", str(chain), "--tls-key-file", str(FIXTURES / "server.key"),
                   "--tls-require-ocsp", "--tls-ocsp-file", str(response)]

        def issue(name):
            cert = FIXTURES / f"{name}.crt"
            serial = openssl("x509", "-in", cert, "-noout", "-serial").strip().split("=", 1)[1]
            index.write_text(f"V\t491231235959Z\t\t{serial}\tunknown\t/CN=synthetic\n", encoding="ascii")
            openssl("ocsp", "-index", index, "-rsigner", issuer, "-rkey", FIXTURES / "ca.key",
                    "-CA", issuer, "-issuer", issuer, "-sha256", "-cert", cert,
                    "-no_nonce", "-nmin", 60, "-resp_no_certs", "-respout", response)
            verify = openssl("ocsp", "-respin", response, "-CAfile", issuer, "-verify_other", issuer,
                             "-issuer", issuer, "-sha256", "-cert", cert, "-no_nonce")
            if ": good" not in verify:
                raise RuntimeError(f"OpenSSL did not verify status for {name}: {verify}")

        issue("server")
        log = work / "server.log"
        with log.open("w") as output, subprocess.Popen(command, stdout=output, stderr=output) as server:
            try:
                until = time.monotonic() + 5
                while not (match := LISTENING.search(log.read_text())):
                    if server.poll() is not None or time.monotonic() >= until:
                        raise RuntimeError(f"TLS startup failed: {log.read_text()}")
                    time.sleep(0.02)
                ctx = ssl.create_default_context(cafile=str(issuer))
                with socket.create_connection(("127.0.0.1", int(match[1])), timeout=2) as tcp:
                    with ctx.wrap_socket(tcp, server_hostname="localhost") as tls:
                        tls.sendall(b"*1\r\n$4\r\nPING\r\n")
                        with tls.makefile("rb") as reader:
                            if reader.readline(8) != b"+PONG\r\n":
                                raise RuntimeError("TLS did not return PONG")
            finally:
                if server.poll() is None:
                    server.terminate()
                    try:
                        server.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        server.kill()
                        server.wait()
                        raise
        print("PASS: OpenSSL-verified staple for the served leaf; TLS PING returned PONG")

        issue("alternate")
        rejected = subprocess.run(command, capture_output=True, text=True, timeout=5, check=False)
        if rejected.returncode == 0 or "OCSP CertID does not identify" not in rejected.stderr:
            raise RuntimeError(f"wrong-leaf staple not rejected by CertID: {rejected.stderr}")
        print("PASS: issuer-signed OpenSSL staple for the other leaf was rejected")


if __name__ == "__main__":
    main()
