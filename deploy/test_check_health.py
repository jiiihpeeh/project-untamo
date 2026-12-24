import importlib.util
import pathlib
import sys
import unittest

_ROOT = pathlib.Path(__file__).resolve().parent
_SPEC = importlib.util.spec_from_file_location("check_health", _ROOT / "check-health.py")
_MODULE = importlib.util.module_from_spec(_SPEC)
assert _SPEC.loader is not None
sys.modules[_SPEC.name] = _MODULE
_SPEC.loader.exec_module(_MODULE)

evaluate = _MODULE.evaluate
Thresholds = _MODULE.Thresholds


class CheckHealthTests(unittest.TestCase):
    def test_healthy_counters_pass(self):
        now = 1_700_000_000
        push = {
            "configErrors": 0,
            "deliveryFailures": 0,
            "deliveryAttempts": 25,
            "lastSuccessAt": (now - 30) * 1000,
        }
        reliability = {
            "syncRequests": 50,
            "syncFailures": 2,
            "authFailures": 5,
            "wsAuthFailures": 1,
        }
        self.assertEqual(evaluate(push, reliability, Thresholds(), now), [])

    def test_push_config_and_delivery_failures_fail(self):
        now = 1_700_000_000
        push = {
            "configErrors": 2,
            "deliveryFailures": 9,
            "deliveryAttempts": 20,
            "lastSuccessAt": (now - 7200) * 1000,
        }
        findings = evaluate(push, {}, Thresholds(), now)
        text = "\n".join(findings)
        self.assertIn("configErrors", text)
        self.assertIn("deliveryFailures", text)
        self.assertIn("stale", text)

    def test_sync_ratio_auth_and_ws_failures_fail(self):
        reliability = {
            "syncRequests": 20,
            "syncFailures": 10,
            "authFailures": 101,
            "wsAuthFailures": 101,
        }
        findings = evaluate({}, reliability, Thresholds(), 1_700_000_000)
        text = "\n".join(findings)
        self.assertIn("sync failure ratio", text)
        self.assertIn("authFailures", text)
        self.assertIn("wsAuthFailures", text)

    def test_absolute_sync_failures_are_enforced_above_min_requests(self):
        reliability = {"syncRequests": 1_000, "syncFailures": 30}
        findings = evaluate({}, reliability, Thresholds(), 1_700_000_000)
        self.assertTrue(any("syncFailures=30 exceeds 20" in item for item in findings), findings)


if __name__ == "__main__":
    unittest.main()
