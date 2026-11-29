#!/usr/bin/env python3
"""Offline controls for scripts/security_review_probe.py."""

from __future__ import annotations

import io
import sys
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import security_review_probe as probe  # noqa: E402


class ProbeTests(unittest.TestCase):
    def test_dry_run_lists_runnable_and_skipped_cases(self):
        buffer = io.StringIO()
        with redirect_stdout(buffer):
            self.assertEqual(0, probe.main(["--dry-run"]))
        plan = buffer.getvalue()
        for case, _ in probe.CASES:
            self.assertIn(case, plan)
        for case in probe.SKIPPED:
            self.assertIn(f"{case}: SKIP", plan)

    def test_every_charter_case_is_runnable_or_skipped_with_a_reason(self):
        self.assertEqual(
            set(probe.RUNNABLE) | set(probe.OWN_SERVER), {case for case, _ in probe.CASES}
        )
        self.assertEqual(
            set(probe.RUNNABLE) | set(probe.OWN_SERVER) | set(probe.SKIPPED),
            {f"P-{index:02d}" for index in range(1, 15)},
        )
        self.assertTrue(set(probe.OWN_SERVER).isdisjoint(probe.RUNNABLE))
        self.assertTrue(all(reason for reason in probe.SKIPPED.values()))

    def test_missing_binary_fails_closed(self):
        buffer = io.StringIO()
        with redirect_stderr(buffer):
            self.assertEqual(2, probe.main(["--binary", "/nonexistent/rillcache"]))
        self.assertIn("missing server binary", buffer.getvalue())

    def test_summary_is_a_table_keyed_by_case(self):
        table = probe.summarize(
            [
                {"case": "P-01", "status": "pass", "detail": "observed as expected"},
                {"case": "P-06", "status": "skip", "detail": "needs TLS material"},
            ]
        )
        lines = table.strip().splitlines()
        self.assertEqual(4, len(lines))
        self.assertIn("| P-01 | pass |", lines[2])
        self.assertIn("| P-06 | skip |", lines[3])


if __name__ == "__main__":
    unittest.main()


class StubClient:
    """Drive a probe case without a socket, so the documented expectations are pinned.

    Each stub instance consumes events in order; a ConnectionError event models the
    server closing the connection.
    """

    events: list = []
    connections: list = []

    def __init__(self, addr: str) -> None:
        self.__class__.connections.append(self)

    def _next(self):
        event = self.__class__.events.pop(0)
        if isinstance(event, Exception):
            raise event
        return event

    def call(self, *args):
        return self._next()

    def send_raw(self, payload: bytes) -> None:
        pass

    def read(self):
        return self._next()

    def close(self) -> None:
        pass


class ProbeCaseTests(unittest.TestCase):
    def stub(self, events):
        stub = type("Stub", (StubClient,), {"events": list(events), "connections": []})
        original = probe.Client
        probe.Client = stub
        self.addCleanup(setattr, probe, "Client", original)
        return stub

    ERR = b"-ERR replication unsupported\r\n"

    def test_no_op_promotion_is_accepted_and_state_is_checked(self):
        stub = self.stub([
            b"+OK\r\n",  # AUTH
            self.ERR, self.ERR, self.ERR, self.ERR,   # EVAL, MODULE, CLUSTER, REPLICAOF host
            b"+OK\r\n", b"+OK\r\n",                # REPLICAOF/SLAVEOF NO ONE
            b"*3\r\n$6\r\nmaster\r\n:0\r\n:0\r\n",  # ROLE
        ])
        self.assertEqual(probe.p14("127.0.0.1:1"), "")
        self.assertEqual(len(stub.connections), 1)

    def test_a_successful_host_form_is_a_finding(self):
        self.stub([b"+OK\r\n", self.ERR, self.ERR, self.ERR, b"+OK\r\n"])
        self.assertIn("unexpectedly succeeded", probe.p14("127.0.0.1:1"))

    def test_no_op_that_changes_the_role_is_a_finding(self):
        self.stub([
            b"+OK\r\n", self.ERR, self.ERR, self.ERR, self.ERR,
            b"+OK\r\n", b"+OK\r\n", b"*3\r\n$5\r\nslave\r\n",
        ])
        self.assertIn("changed the role", probe.p14("127.0.0.1:1"))

    def test_closed_connection_after_a_limit_is_a_valid_refusal(self):
        stub = self.stub([
            b"+OK\r\n",            # AUTH
            b"+PONG\r\n",          # byte-fragmented PING
            ConnectionError("closed"),  # over-limit inline request closes the socket
            b"+OK\r\n",            # fresh connection: AUTH
            b"+PONG\r\n",          # fresh connection: PING
        ])
        self.assertEqual(probe.p08("127.0.0.1:1"), "")
        self.assertEqual(len(stub.connections), 2)

    def test_unhealthy_server_after_the_limit_is_a_finding(self):
        self.stub([
            b"+OK\r\n", b"+PONG\r\n", ConnectionError("closed"),
            b"+OK\r\n", b"-ERR nope\r\n",
        ])
        self.assertIn("unhealthy", probe.p08("127.0.0.1:1"))
