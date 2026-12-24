#!/usr/bin/env python3
"""Evaluate Untamo owner reliability/push endpoints against alert thresholds.

Requires an owner session token and admin token (the same headers used for
/admin/push-status and /admin/reliability-status). Exits non-zero when any
critical threshold is breached. No response payloads or secrets are printed.
"""
from __future__ import annotations

import argparse
import json
import sys
import time
import urllib.error
import urllib.request
from dataclasses import dataclass


@dataclass
class Thresholds:
    max_push_config_errors: int = 0
    max_push_delivery_failures: int = 5
    stale_push_seconds: int = 3600
    min_sync_requests: int = 10
    max_sync_failure_ratio: float = 0.2
    max_sync_failures: int = 20
    max_auth_failures: int = 100
    max_ws_auth_failures: int = 100


def evaluate(
    push: dict,
    reliability: dict,
    thresholds: Thresholds,
    now: int | None = None,
) -> list[str]:
    """Return a list of critical findings (empty means healthy)."""
    now = int(time.time()) if now is None else now
    findings: list[str] = []

    config_errors = int(push.get("configErrors", 0))
    if config_errors > thresholds.max_push_config_errors:
        findings.append(
            f"push configErrors={config_errors} exceeds {thresholds.max_push_config_errors}"
        )

    delivery_failures = int(push.get("deliveryFailures", 0))
    if delivery_failures > thresholds.max_push_delivery_failures:
        findings.append(
            "push deliveryFailures="
            f"{delivery_failures} exceeds {thresholds.max_push_delivery_failures}"
        )

    attempts = int(push.get("deliveryAttempts", 0))
    last_success = int(push.get("lastSuccessAt", 0))
    if attempts > 0 and last_success > 0:
        age = now - last_success // 1000
        if age > thresholds.stale_push_seconds:
            findings.append(
                f"push lastSuccessAt is stale by {age}s (limit {thresholds.stale_push_seconds}s)"
            )
    elif attempts > 0 and delivery_failures > 0 and last_success == 0:
        findings.append("push delivery attempts failed with no recorded success")

    sync_requests = int(reliability.get("syncRequests", 0))
    sync_failures = int(reliability.get("syncFailures", 0))
    if sync_requests >= thresholds.min_sync_requests:
        ratio = sync_failures / sync_requests
        if ratio > thresholds.max_sync_failure_ratio:
            findings.append(
                f"sync failure ratio {ratio:.2f} exceeds {thresholds.max_sync_failure_ratio:.2f}"
            )
    elif sync_failures > thresholds.max_sync_failures:
        findings.append(
            f"syncFailures={sync_failures} exceeds {thresholds.max_sync_failures}"
        )

    auth_failures = int(reliability.get("authFailures", 0))
    if auth_failures > thresholds.max_auth_failures:
        findings.append(
            f"authFailures={auth_failures} exceeds {thresholds.max_auth_failures}"
        )
    ws_auth_failures = int(reliability.get("wsAuthFailures", 0))
    if ws_auth_failures > thresholds.max_ws_auth_failures:
        findings.append(
            f"wsAuthFailures={ws_auth_failures} exceeds {thresholds.max_ws_auth_failures}"
        )

    return findings


def fetch_json(url: str, token: str, admin_token: str, timeout: float) -> dict:
    request = urllib.request.Request(
        url,
        headers={
            "Accept": "application/json",
            "token": token,
            "adminToken": admin_token,
        },
    )
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return json.loads(response.read())


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", required=True)
    parser.add_argument("--token", default="")
    parser.add_argument("--admin-token", default="")
    parser.add_argument("--timeout", type=float, default=10.0)
    parser.add_argument("--max-push-config-errors", type=int, default=0)
    parser.add_argument("--max-push-delivery-failures", type=int, default=5)
    parser.add_argument("--stale-push-seconds", type=int, default=3600)
    parser.add_argument("--min-sync-requests", type=int, default=10)
    parser.add_argument("--max-sync-failure-ratio", type=float, default=0.2)
    parser.add_argument("--max-sync-failures", type=int, default=20)
    parser.add_argument("--max-auth-failures", type=int, default=100)
    parser.add_argument("--max-ws-auth-failures", type=int, default=100)
    args = parser.parse_args(argv)

    base = args.base_url.rstrip("/")
    thresholds = Thresholds(
        max_push_config_errors=args.max_push_config_errors,
        max_push_delivery_failures=args.max_push_delivery_failures,
        stale_push_seconds=args.stale_push_seconds,
        min_sync_requests=args.min_sync_requests,
        max_sync_failure_ratio=args.max_sync_failure_ratio,
        max_sync_failures=args.max_sync_failures,
        max_auth_failures=args.max_auth_failures,
        max_ws_auth_failures=args.max_ws_auth_failures,
    )
    try:
        push = fetch_json(f"{base}/admin/push-status", args.token, args.admin_token, args.timeout)
        reliability = fetch_json(
            f"{base}/admin/reliability-status", args.token, args.admin_token, args.timeout
        )
    except (urllib.error.URLError, urllib.error.HTTPError, ValueError) as error:
        print(f"FAIL unable to query health endpoints: {type(error).__name__}", file=sys.stderr)
        return 2

    findings = evaluate(push, reliability, thresholds)
    if findings:
        for finding in findings:
            print(f"FAIL {finding}")
        return 1
    print("OK push and reliability counters are within thresholds")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
