#!/usr/bin/env python3
"""Offline contracts for the disposable pilot-host client."""

import contextlib
import io
import os
import argparse
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import pilot_host


class PilotHostTests(unittest.TestCase):
    def test_dry_run_renders_recipe_and_never_needs_a_token(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "evidence"
            with mock.patch.dict(os.environ, {}, clear=False):
                os.environ.pop("HCLOUD_TOKEN", None)
                calls = []
                real_run = subprocess.run
                def fake(argv, *args, **kwargs):
                    calls.append(argv)
                    if argv and argv[0] == "git":
                        return real_run(argv, *args, **kwargs)
                    raise AssertionError(f"dry-run invoked {argv}")
                with mock.patch.object(subprocess, "run", side_effect=fake):
                    code = pilot_host.main([
                        "run", "--commit", "HEAD", "--dry-run",
                        "--label", "pilot-test", "--output", str(output),
                    ])
            self.assertEqual(code, 0)
            self.assertEqual([call for call in calls if call[0] != "git"], [])
            recipe = output.parent / "pilot-test.cloud-init.yaml"
            text = recipe.read_text()
            self.assertNotIn("__COMMIT__", text)
            self.assertNotIn("__LABEL__", text)
            self.assertIn("pilot-test", text)
            self.assertIn("systemd-run --on-active=", text)
            self.assertIn("/var/lib/pilot/DONE", text)

    def test_token_comes_from_file_or_environment(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "token"
            path.write_text("  secret-token\n")
            self.assertEqual(pilot_host.read_token(path), "secret-token")
            with mock.patch.dict(os.environ, {"HCLOUD_TOKEN": "env-token"}):
                self.assertEqual(pilot_host.read_token(None), "env-token")
            with mock.patch.dict(os.environ, {}, clear=True):
                with self.assertRaises(pilot_host.PilotError):
                    pilot_host.read_token(None)

    def test_recipe_rejects_unrendered_or_invalid_values(self):
        text = pilot_host.render_recipe("a" * 40, "pilot-test", "standard", 3600)
        self.assertNotIn("__COMMIT__", text)
        self.assertIn("a" * 40, text)
        with self.assertRaises(pilot_host.PilotError):
            pilot_host.render_recipe("HEAD", "pilot-test", "standard", 3600)
        with self.assertRaises(pilot_host.PilotError):
            pilot_host.render_recipe("a" * 40, "pilot-test", "unknown", 3600)

    def test_label_validation_is_bounded(self):
        self.assertEqual(pilot_host.validate_label("pilot-abc123"), "pilot-abc123")
        for value in ("", "-pilot", "pilot-", "Pilot", "pilot_1", "a" * 64):
            with self.assertRaises(Exception):
                pilot_host.validate_label(value)

    def test_create_passes_token_only_through_the_child_environment(self):
        client = pilot_host.Hcloud("top-secret")
        completed = mock.Mock(returncode=0, stdout='{"server":{"public_net":{"ipv4":{"ip":"198.51.100.2"}}}}', stderr="")
        with mock.patch.object(subprocess, "run", return_value=completed) as run:
            ip = client.create(
                name="pilot-test", server_type="ccx33", image="ubuntu-24.04",
                location="nbg1", ssh_key="pilot", user_data=Path("/tmp/recipe.yaml"),
            )
        self.assertEqual(ip, "198.51.100.2")
        self.assertEqual(run.call_count, 1)
        argv = run.call_args.args[0]
        self.assertEqual(argv[:3], ["hcloud", "server", "create"])
        self.assertIn("rillcache-pilot=1", argv)
        self.assertIn("run=pilot-test", argv)
        self.assertNotIn("top-secret", " ".join(argv))
        self.assertEqual(run.call_args.kwargs["env"]["HCLOUD_TOKEN"], "top-secret")

    def test_cleanup_uses_the_cloud_label_selector(self):
        client = pilot_host.Hcloud("token")
        listed = mock.Mock(returncode=0, stdout='[{"name":"pilot-a"},{"name":"pilot-b"}]', stderr="")
        deleted = mock.Mock(returncode=0, stdout="", stderr="")
        with mock.patch.object(subprocess, "run", side_effect=[listed, deleted, deleted]) as run:
            names = client.find("pilot-a")
            self.assertEqual(names, ["pilot-a", "pilot-b"])
            for name in names:
                client.destroy(name)
        self.assertIn("rillcache-pilot=1,run=pilot-a", run.call_args_list[0].args[0])


    def _run_namespace(self, output, *, keep):
        return argparse.Namespace(
            token_file=None, label="pilot-test", commit="HEAD", profile="standard",
            max_lifetime=60, server_type="ccx33", image="ubuntu-24.04", location="nbg1",
            ssh_key="pilot", ssh_identity=None, output=output, keep_on_failure=keep, dry_run=False,
        )

    def test_failure_destroys_the_host_unless_keep_on_failure(self):
        class FakeHcloud:
            def __init__(self, token, dry_run=False):
                self.destroyed = []
                self.actions = []
            def create(self, **_):
                return "198.51.100.3"
            def destroy(self, name):
                self.destroyed.append(name)

        for keep, expected in ((False, ["pilot-test"]), (True, [])):
            with tempfile.TemporaryDirectory() as directory:
                output = Path(directory) / "evidence"
                created = []
                original = pilot_host.Hcloud
                def factory(token, dry_run=False):
                    client = FakeHcloud(token, dry_run)
                    created.append(client)
                    return client
                with mock.patch.dict(os.environ, {"HCLOUD_TOKEN": "token"}), \
                     mock.patch.object(pilot_host, "Hcloud", side_effect=factory), \
                     mock.patch.object(pilot_host, "ssh_ready", return_value=False), \
                     mock.patch.object(pilot_host.time, "monotonic", side_effect=[0, 120]), \
                     mock.patch.object(pilot_host.time, "sleep"):
                    with self.assertRaises(pilot_host.PilotError):
                        pilot_host.run(self._run_namespace(output, keep=keep))
                self.assertEqual(created[0].destroyed, expected)
                self.assertEqual(original, pilot_host.Hcloud)

    def test_interrupt_still_attempts_cleanup(self):
        class FakeHcloud:
            def __init__(self, token, dry_run=False):
                self.destroyed = []
            def create(self, **_):
                return "198.51.100.4"
            def destroy(self, name):
                self.destroyed.append(name)

        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "evidence"
            created = []
            def factory(token, dry_run=False):
                client = FakeHcloud(token, dry_run)
                created.append(client)
                return client
            with mock.patch.dict(os.environ, {"HCLOUD_TOKEN": "token"}), \
                 mock.patch.object(pilot_host, "Hcloud", side_effect=factory), \
                 mock.patch.object(pilot_host, "ssh_ready", side_effect=KeyboardInterrupt):
                code = pilot_host.run(self._run_namespace(output, keep=False))
            self.assertEqual(code, 130)
            self.assertEqual(created[0].destroyed, ["pilot-test"])

    def test_recipe_states_both_elapsed_limits(self):
        text = pilot_host.render_recipe("b" * 40, "pilot-test", "extended", 1800)
        self.assertIn('lifetime="1800"', text)
        self.assertIn("systemd-run --on-active=\"${lifetime}s\"", text)


if __name__ == "__main__":
    unittest.main()
