import http.server
import json
import os
import pathlib
import stat
import subprocess
import tempfile
import threading
import unittest

_ROOT = pathlib.Path(__file__).resolve().parent
_COLLECT = _ROOT / "collect-metrics.py"


class _Handler(http.server.BaseHTTPRequestHandler):
    seen_headers: list[dict[str, str]] = []
    fail = False

    def do_GET(self) -> None:  # noqa: N802
        if self.fail:
            self.send_response(503)
            self.end_headers()
            return
        if self.path == "/admin/push-status":
            body = {
                "enabled": True,
                "subscriptions": 2,
                "deliveryAttempts": 10,
                "deliveryFailures": 1,
                "lastSuccessAt": 1700000000000,
                "lastDeliveryLatencyMs": 42,
                "lastError": "secret push endpoint https://push.example/token",
                "secretExtra": "must-not-be-stored",
            }
        elif self.path == "/admin/reliability-status":
            body = {
                "authFailures": 3,
                "syncRequests": 50,
                "syncFailures": 2,
                "alarmCreates": 4,
                "wsReconnects": 1,
                "wsSessionClosed": 2,
                "privateExtra": "alarm label must-not-be-stored",
            }
        else:
            self.send_response(404)
            self.end_headers()
            return
        payload = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)
        type(self).seen_headers.append(
            {
                "token": self.headers.get("token", ""),
                "adminToken": self.headers.get("adminToken", ""),
            }
        )

    def log_message(self, _format: str, *_args: object) -> None:
        return


class CollectMetricsTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), _Handler)
        cls.port = cls.server.server_address[1]
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()

    @classmethod
    def tearDownClass(cls) -> None:
        cls.server.shutdown()
        cls.server.server_close()

    def setUp(self) -> None:
        _Handler.seen_headers = []
        _Handler.fail = False
        self._temp = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self._temp.name)

    def tearDown(self) -> None:
        self._temp.cleanup()

    def _run(self, output: pathlib.Path) -> subprocess.CompletedProcess:
        return subprocess.run(
            [
                "python3",
                str(_COLLECT),
                "--base-url",
                f"http://127.0.0.1:{self.port}",
                "--token",
                "session-secret-token",
                "--admin-token",
                "admin-secret-token",
                "--output",
                str(output),
            ],
            capture_output=True,
            text=True,
        )

    def test_appends_allowlisted_numeric_snapshot_only(self) -> None:
        output = self.root / "metrics" / "metrics.jsonl"
        result = self._run(output)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(output.is_file())
        self.assertEqual(stat.S_IMODE(output.stat().st_mode), 0o600)

        lines = output.read_text(encoding="utf-8").splitlines()
        self.assertEqual(len(lines), 1)
        record = json.loads(lines[0])
        self.assertIsInstance(record["ts"], int)
        self.assertEqual(record["push"]["subscriptions"], 2)
        self.assertEqual(record["push"]["deliveryAttempts"], 10)
        self.assertEqual(record["push"]["lastDeliveryLatencyMs"], 42)
        self.assertEqual(record["reliability"]["syncRequests"], 50)
        self.assertEqual(record["reliability"]["alarmCreates"], 4)
        raw = lines[0]
        for forbidden in (
            "session-secret-token",
            "admin-secret-token",
            "secret push endpoint",
            "must-not-be-stored",
            "lastError",
            "enabled",
        ):
            self.assertNotIn(forbidden, raw)
        self.assertEqual(_Handler.seen_headers[0]["token"], "session-secret-token")
        self.assertEqual(_Handler.seen_headers[0]["adminToken"], "admin-secret-token")

        second = self._run(output)
        self.assertEqual(second.returncode, 0, second.stderr)
        self.assertEqual(len(output.read_text(encoding="utf-8").splitlines()), 2)

    def test_fetch_failure_does_not_append(self) -> None:
        output = self.root / "metrics.jsonl"
        output.write_text('{"existing":true}\n', encoding="utf-8")
        _Handler.fail = True
        result = self._run(output)
        self.assertEqual(result.returncode, 2)
        self.assertEqual(output.read_text(encoding="utf-8"), '{"existing":true}\n')


if __name__ == "__main__":
    unittest.main()
