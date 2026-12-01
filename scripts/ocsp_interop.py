#!/usr/bin/env python3
"""Exercise native TLS startup, PING and opt-in OCSP fetching with OpenSSL.

Two paths are covered:

* a static staple: OpenSSL issues and independently verifies the response, the
  server serves it, and the other leaf's staple is refused;
* the fetch path (issue #869): a local responder serves the OpenSSL response, the
  server fetches, validates and publishes it through the reload trigger, a TLS
  client receives the fetched staple, and a revoked answer refuses startup.
"""

import argparse
import contextlib
import http.server
import pathlib
import re
import socket
import ssl
import subprocess
import tempfile
import threading
import time

FIXTURES = pathlib.Path(__file__).resolve().parents[1] / "tests/fixtures/tls"
LISTENING = re.compile(r"TLS 1\.3 listening on 127\.0\.0\.1:(\d+)")


def openssl(*args):
    return subprocess.check_output(["openssl", *map(str, args)], text=True, timeout=10)


class Responder(http.server.ThreadingHTTPServer):
    """Serve one fixed DER body to every OCSP POST."""

    daemon_threads = True

    def __init__(self, body):
        self.body = body
        super().__init__(("127.0.0.1", 0), _Handler)

    @property
    def url(self):
        return f"http://127.0.0.1:{self.server_address[1]}/ocsp"


class _Handler(http.server.BaseHTTPRequestHandler):
    def do_POST(self):  # noqa: N802 - stdlib handler name
        length = int(self.headers.get("Content-Length", "0"))
        request = self.rfile.read(length)
        if not request:
            self.send_error(400, "empty OCSP request")
            return
        body = self.server.body
        self.send_response(200)
        self.send_header("Content-Type", "application/ocsp-response")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):  # keep the drill output readable
        return


@contextlib.contextmanager
def responder(body):
    server = Responder(body)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield server
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)


def stapled_status(port, issuer):
    output = subprocess.run(
        ["openssl", "s_client", "-connect", f"127.0.0.1:{port}", "-servername", "localhost",
         "-CAfile", str(issuer), "-status"],
        input="", capture_output=True, text=True, timeout=10, check=False,
    ).stdout
    if "OCSP response: no response sent" in output:
        return None
    if "OCSP Response Status: successful" not in output:
        raise RuntimeError(f"unexpected OCSP status block: {output[-400:]}")
    return True


def wait_listening(log, server, until):
    while not (match := LISTENING.search(log.read_text())):
        if server.poll() is not None or time.monotonic() >= until:
            raise RuntimeError(f"TLS startup failed: {log.read_text()}")
        time.sleep(0.02)
    return int(match[1])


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

        # Fetch path: no pre-seeded staple, one local responder, reload trigger.
        issue("server")
        good = response.read_bytes()
        revoke = work / "revoked-response.der"
        openssl("ocsp", "-index", index, "-rsigner", issuer, "-rkey", FIXTURES / "ca.key",
                "-CA", issuer, "-issuer", issuer, "-sha256", "-cert", leaf, "-no_nonce",
                "-nmin", 60, "-resp_no_certs", "-respout", revoke)
        revoked_index = work / "revoked-index"
        serial = openssl("x509", "-in", leaf, "-noout", "-serial").strip().split("=", 1)[1]
        revoked_index.write_text(
            f"R\t491231235959Z\t501231235959Z\t{serial}\tunknown\t/CN=synthetic\n",
            encoding="ascii",
        )
        openssl("ocsp", "-index", revoked_index, "-rsigner", issuer, "-rkey", FIXTURES / "ca.key",
                "-CA", issuer, "-issuer", issuer, "-sha256", "-cert", leaf, "-no_nonce",
                "-nmin", 60, "-resp_no_certs", "-respout", revoke)
        fetched = work / "fetched.der"
        trigger = work / "trigger"
        trigger.write_text("seed", encoding="ascii")
        with responder(good) as served:
            fetch_command = [
                str(args.binary.resolve()), "--bind", "127.0.0.1:0", "--tls-bind", "127.0.0.1:0",
                "--tls-cert-file", str(chain), "--tls-key-file", str(FIXTURES / "server.key"),
                "--tls-require-ocsp", "--tls-ocsp-file", str(fetched),
                "--tls-reload-trigger", str(trigger), "--tls-ocsp-fetch", served.url,
                "--tls-ocsp-fetch-timeout-ms", "1000",
            ]
            fetch_log = work / "fetch.log"
            with fetch_log.open("w") as output, subprocess.Popen(
                fetch_command, stdout=output, stderr=output
            ) as server:
                try:
                    port = wait_listening(fetch_log, server, time.monotonic() + 10)
                    if stapled_status(port, issuer) is None:
                        raise RuntimeError("the fetched staple was not served to a TLS client")
                finally:
                    if server.poll() is None:
                        server.terminate()
                        server.wait(timeout=5)
        if fetched.read_bytes() != good:
            raise RuntimeError("the published staple is not the validated response")
        if trigger.read_text(encoding="ascii") == "seed":
            raise RuntimeError("the reload trigger was not advanced")
        print("PASS: fetched staple validated, published, served and trigger advanced")

        # A fresh cache forces the revoked answer to be the one consulted.
        fetched.unlink()
        with responder(revoke.read_bytes()):
            rejected = subprocess.run(
                fetch_command, capture_output=True, text=True, timeout=20, check=False
            )
        if rejected.returncode == 0 or "no usable staple" not in rejected.stderr:
            raise RuntimeError(f"a revoked fetched response did not refuse startup: {rejected.stderr}")
        print("PASS: revoked fetched response refused startup (fail closed)")


if __name__ == "__main__":
    main()
