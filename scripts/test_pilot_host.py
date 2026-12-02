#!/usr/bin/env python3
"""Tests for the disposable pilot host driver (issue #888).

The important properties are that the token never reaches a command line, that
the rendered recipe is complete, and that the server is destroyed on success, on
failure and on an unexpected exception.
"""

from __future__ import annotations

import importlib.util
import json
import os
import re
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("pilot_host", ROOT / "scripts/pilot_host.py")
pilot_host = importlib.util.module_from_spec(SPEC)
sys.modules.setdefault(SPEC.name, pilot_host)
SPEC.loader.exec_module(pilot_host)


def write_status(destination: Path, value: str) -> None:
    path = Path(destination) / "env" / "exit.txt"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(value + "\n", encoding="utf-8")


class TokenTests(unittest.TestCase):
    def test_token_file_is_used_and_stripped(self):
        with tempfile.NamedTemporaryFile("w", delete=False) as handle:
            handle.write("super-secret\n")
            path = Path(handle.name)
        self.addCleanup(path.unlink)
        self.assertEqual(pilot_host.read_token(path), "super-secret")

    def test_empty_token_file_is_rejected(self):
        with tempfile.NamedTemporaryFile("w", delete=False) as handle:
            handle.write("\n")
            path = Path(handle.name)
        self.addCleanup(path.unlink)
        with self.assertRaises(SystemExit):
            pilot_host.read_token(path)

    def test_environment_token_is_used_when_no_file_is_given(self):
        with mock.patch.dict(os.environ, {"HCLOUD_TOKEN": "from-env"}):
            self.assertEqual(pilot_host.read_token(None), "from-env")

    def test_missing_token_names_both_options(self):
        with mock.patch.dict(os.environ, {}, clear=True):
            with self.assertRaises(SystemExit) as raised:
                pilot_host.read_token(None)
            self.assertIn("--token-file", str(raised.exception))

    def test_token_is_passed_through_the_environment(self):
        environment = pilot_host.base_env("super-secret")
        self.assertEqual(environment["HCLOUD_TOKEN"], "super-secret")


class RenderTests(unittest.TestCase):
    def values(self) -> dict[str, str]:
        return {
            "REPO": "https://example.invalid/repo",
            "COMMIT": "deadbeef",
            "PROFILE": "matrix",
            "RUN_ID": "pilot-test",
            "MAX_LIFETIME_MIN": "120",
        }

    def test_the_recipe_renders_completely(self):
        text = pilot_host.render(pilot_host.TEMPLATE, self.values())
        self.assertNotIn("@@", text)
        self.assertIn("deadbeef", text)
        self.assertIn("shutdown -h +120", text)
        self.assertIn("BUILD_TLS=yes", text)

    def test_a_missing_value_fails_loudly(self):
        values = self.values()
        del values["COMMIT"]
        with self.assertRaises(ValueError) as raised:
            pilot_host.render(pilot_host.TEMPLATE, values)
        self.assertIn("COMMIT", str(raised.exception))

    def test_the_recipe_powers_off_even_without_the_run(self):
        text = pilot_host.render(pilot_host.TEMPLATE, self.values())
        self.assertIn("shutdown -h +120", text)
        self.assertNotIn("shutdown -h +1'", text, "the sentinel must not trigger an immediate poweroff")

    def test_the_recipe_sets_a_root_home_before_using_it(self):
        text = pilot_host.render(pilot_host.TEMPLATE, self.values())
        self.assertIn('export HOME="${HOME:-/root}"', text)
        self.assertLess(text.index("export HOME="), text.index('$HOME/.cargo/env'))

    def test_every_recipe_script_exists(self):
        text = pilot_host.render(pilot_host.TEMPLATE, self.values())
        references = set(re.findall(r"scripts/[A-Za-z0-9_./-]+\.py", text))
        self.assertIn("scripts/pr-performance-gate.py", references)
        self.assertIn("scripts/dotnet_benchmark.py", references)
        self.assertIn('scripts/dotnet_benchmark.py --managed', text)
        self.assertIn('--output "$EVIDENCE/dotnet"', text)
        self.assertNotIn("scripts/upstream/daily.py --smoke", text)
        for reference in sorted(references):
            self.assertTrue((ROOT / reference).is_file(), f"recipe references missing {reference}")

    def test_the_recipe_publishes_status_and_logs_with_evidence(self):
        text = pilot_host.render(pilot_host.TEMPLATE, self.values())
        self.assertIn('$EVIDENCE/env/exit.txt', text)
        self.assertIn('$EVIDENCE/run.log', text)

    def test_the_recipe_never_contains_a_token(self):
        text = pilot_host.render(pilot_host.TEMPLATE, self.values())
        self.assertNotIn("HCLOUD_TOKEN", text)
        self.assertNotIn("token", text.lower())


class CommandTests(unittest.TestCase):
    def test_create_arguments_never_carry_the_token(self):
        arguments = pilot_host.create_arguments(
            name="pilot-x",
            server_type="ccx33",
            location="hel1",
            image="ubuntu-24.04",
            ssh_key="pilot",
            user_data=Path("/tmp/u.yaml"),
        )
        self.assertEqual(arguments[:2], ["server", "create"])
        self.assertIn("--label", arguments)
        self.assertIn("pilot-run=pilot-x", arguments)
        self.assertFalse(any("token" in argument.lower() for argument in arguments))

    def test_parse_server_reads_the_public_ip(self):
        payload = json.dumps(
            {"server": {"name": "pilot-x", "public_net": {"ipv4": {"ip": "203.0.113.7"}}}}
        )
        self.assertEqual(pilot_host.parse_server(payload), ("203.0.113.7", "pilot-x"))


class PaidHourTests(unittest.TestCase):
    def test_a_short_profile_is_refused_by_default(self):
        message = pilot_host.paid_hour_check("gate", 50, False)
        self.assertIsNotNone(message)
        self.assertIn("every started hour in full", message)
        self.assertIn("hour", message)

    def test_the_hour_profile_is_allowed(self):
        self.assertIsNone(pilot_host.paid_hour_check("hour", 50, False))
        self.assertIsNone(pilot_host.paid_hour_check("matrix", 50, False))

    def test_explicit_opt_in_allows_a_short_run(self):
        self.assertIsNone(pilot_host.paid_hour_check("gate", 50, True))
        self.assertIsNone(pilot_host.paid_hour_check("gate", 10, False))

    def test_matrix_requires_enough_time_before_a_token_is_needed(self):
        for profile in ("matrix", "both"):
            with self.subTest(profile=profile), mock.patch.object(pilot_host, "read_token") as token:
                with self.assertRaises(SystemExit) as raised:
                    pilot_host.main(["run", "--ssh-key", "pilot", "--profile", profile,
                                     "--max-lifetime", "600"])
                self.assertEqual(raised.exception.code, 2)
                token.assert_not_called()

    def test_utilisation_counts_full_billed_hours(self):
        self.assertEqual(pilot_host.utilisation(47 * 60)[:2], (47, 1))
        self.assertEqual(pilot_host.utilisation(3 * 60)[:2], (3, 1))
        self.assertEqual(pilot_host.utilisation(75 * 60)[:2], (75, 2))
        used, hours, percent = pilot_host.utilisation(55 * 60)
        self.assertEqual((used, hours), (55, 1))
        self.assertAlmostEqual(percent, 91.7, places=1)


class LifecycleTests(unittest.TestCase):
    def settings(self, keep: bool) -> "pilot_host.RunSettings":
        return pilot_host.RunSettings(
            server_type="ccx33",
            location="hel1",
            image="ubuntu-24.04",
            ssh_key="pilot",
            ssh_user="root",
            commit="deadbeef",
            repo="https://example.invalid/repo",
            profile="matrix",
            max_lifetime=30,
            keep_on_failure=keep,
            evidence=Path(tempfile.mkdtemp()),
        )

    def patches(self, *, created: bool, sentinel: bool, collect_error: bool = False):
        create_payload = json.dumps(
            {"server": {"name": "pilot-x", "public_net": {"ipv4": {"ip": "203.0.113.7"}}}}
        )
        return (
            mock.patch.object(
                pilot_host,
                "hcloud",
                return_value=mock.Mock(
                    returncode=0 if created else 1,
                    stdout=create_payload,
                    stderr="denied",
                ),
            ),
            mock.patch.object(pilot_host, "wait_for_sentinel", return_value=sentinel),
            mock.patch.object(
                pilot_host,
                "collect",
                side_effect=RuntimeError("boom") if collect_error else None,
            ) if collect_error else mock.patch.object(
                pilot_host,
                "collect",
                side_effect=lambda **kwargs: write_status(kwargs["destination"], "0"),
            ),
            mock.patch.object(pilot_host, "destroy"),
        )

    def test_a_successful_run_destroys_the_server(self):
        create, wait, collect, destroy = self.patches(created=True, sentinel=True)
        with create as create_mock, wait, collect, destroy as destroy_mock:
            self.assertEqual(pilot_host.run(self.settings(False), "token"), 0)
            self.assertTrue(create_mock.called)
            destroy_mock.assert_called_once()

    def test_a_failed_recipe_still_destroys_the_server(self):
        create, wait, collect, destroy = self.patches(created=True, sentinel=False)
        with create, wait, collect, destroy as destroy_mock:
            self.assertEqual(pilot_host.run(self.settings(False), "token"), 1)
            destroy_mock.assert_called_once()

    def test_collection_failure_still_destroys_the_server(self):
        create, wait, collect, destroy = self.patches(
            created=True, sentinel=True, collect_error=True
        )
        with create, wait, collect, destroy as destroy_mock:
            with self.assertRaises(RuntimeError):
                pilot_host.run(self.settings(False), "token")
            destroy_mock.assert_called_once()

    def test_keep_on_failure_keeps_but_reports_the_cleanup(self):
        create, wait, collect, destroy = self.patches(created=True, sentinel=False)
        with create, wait, collect, destroy as destroy_mock:
            self.assertEqual(pilot_host.run(self.settings(True), "token"), 1)
            destroy_mock.assert_not_called()

    def test_a_failed_create_destroys_nothing(self):
        create, wait, collect, destroy = self.patches(created=False, sentinel=False)
        with create, wait, collect, destroy as destroy_mock:
            self.assertEqual(pilot_host.run(self.settings(False), "token"), 1)
            destroy_mock.assert_not_called()


    def test_a_nonzero_recipe_exit_fails_the_run(self):
        create, wait, collect, destroy = self.patches(created=True, sentinel=True)
        with create, wait, mock.patch.object(
            pilot_host,
            "collect",
            side_effect=lambda **kwargs: write_status(kwargs["destination"], "4"),
        ), destroy as destroy_mock:
            self.assertEqual(pilot_host.run(self.settings(False), "token"), 1)
            destroy_mock.assert_called_once()

    def test_a_missing_recipe_exit_fails_the_run(self):
        create, wait, collect, destroy = self.patches(created=True, sentinel=True)
        with create, wait, mock.patch.object(
            pilot_host,
            "collect",
            side_effect=lambda **kwargs: Path(kwargs["destination"]).mkdir(parents=True, exist_ok=True),
        ), destroy:
            self.assertEqual(pilot_host.run(self.settings(False), "token"), 1)


class InterfaceTests(unittest.TestCase):
    def test_dry_run_touches_no_cloud(self):
        with mock.patch.object(pilot_host, "hcloud") as cloud, mock.patch.object(
            pilot_host, "read_token"
        ) as token:
            self.assertEqual(pilot_host.main(["run", "--dry-run"]), 0)
            cloud.assert_not_called()
            token.assert_not_called()

    def test_cleanup_requires_a_label(self):
        with self.assertRaises(SystemExit):
            pilot_host.main(["cleanup", "--dry-run"])

    def test_powered_off_host_stops_the_wait(self):
        with mock.patch.object(pilot_host.subprocess, "run", return_value=mock.Mock(returncode=255)):
            self.assertFalse(
                pilot_host.wait_for_sentinel(
                    ip="203.0.113.7", user="root", deadline=float("inf"),
                    interval=0, host_off=lambda: True,
                )
            )

    def test_max_lifetime_must_be_at_least_ten_minutes(self):
        with self.assertRaises(SystemExit):
            pilot_host.main(["run", "--max-lifetime", "5", "--dry-run"])


if __name__ == "__main__":
    unittest.main()
