#!/usr/bin/env python3
"""Append a durable, privacy-safe metrics snapshot to a JSONL file.

Fetches owner-authenticated /admin/push-status and /admin/reliability-status and
writes only aggregate numeric fields plus a timestamp. Secrets, tokens, emails,
alarm contents, and free-form error strings are never stored. Run once per
interval from cron/systemd/monitoring; exits non-zero without appending on
fetch/parse errors.
"""
from __future__ import annotations

import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

PUSH_FIELDS = (
    "subscriptions",
    "webPushSubscriptions",
    "autopushSubscriptions",
    "bridgeUsers",
    "bridgeChannels",
    "pendingDeliveries",
    "deliveryAttempts",
    "deliverySuccesses",
    "deliveryFailures",
    "deliveryRetries",
    "deliveryPruned",
    "configErrors",
    "lastSuccessAt",
    "lastFailureAt",
    "lastDeliveryLatencyMs",
    "maxDeliveryLatencyMs",
    "averageDeliveryLatencyMs",
)

RELIABILITY_FIELDS = (
    "authFailures",
    "syncRequests",
    "syncFailures",
    "alarmCreates",
    "alarmUpdates",
    "alarmDeletes",
    "alarmCreateFailures",
    "alarmUpdateFailures",
    "alarmDeleteFailures",
    "deviceCreates",
    "deviceUpdates",
    "deviceDeletes",
    "timerCreates",
    "timerUpdates",
    "timerDeletes",
    "wsConnections",
    "wsReconnects",
    "wsAuthFailures",
    "wsClientClosed",
    "wsSlowDisconnects",
    "wsServerClosed",
    "wsSessionClosed",
)


def _numeric_fields(source: dict, fields: tuple[str, ...]) -> dict:
    result: dict[str, int | float] = {}
    for name in fields:
        value = source.get(name)
        if isinstance(value, bool):
            continue
        if isinstance(value, (int, float)):
            result[name] = value
    return result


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
        payload = json.loads(response.read())
    if not isinstance(payload, dict):
        raise ValueError("metrics endpoint did not return a JSON object")
    return payload


def build_snapshot(
    push: dict,
    reliability: dict,
    now: int | None = None,
) -> dict:
    return {
        "ts": int(time.time()) if now is None else int(now),
        "push": _numeric_fields(push, PUSH_FIELDS),
        "reliability": _numeric_fields(reliability, RELIABILITY_FIELDS),
    }


def append_snapshot(path: Path, snapshot: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    line = json.dumps(snapshot, separators=(",", ":"), sort_keys=True) + "\n"
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
    try:
        os.write(fd, line.encode("utf-8"))
    finally:
        os.close(fd)
    try:
        os.chmod(path, 0o600)
    except OSError:
        pass


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", required=True)
    parser.add_argument("--token", default="")
    parser.add_argument("--admin-token", default="")
    parser.add_argument("--output", required=True)
    parser.add_argument("--timeout", type=float, default=10.0)
    args = parser.parse_args(argv)

    base = args.base_url.rstrip("/")
    try:
        push = fetch_json(
            f"{base}/admin/push-status", args.token, args.admin_token, args.timeout
        )
        reliability = fetch_json(
            f"{base}/admin/reliability-status",
            args.token,
            args.admin_token,
            args.timeout,
        )
    except (urllib.error.URLError, urllib.error.HTTPError, ValueError) as error:
        print(
            f"FAIL unable to collect metrics: {type(error).__name__}",
            file=sys.stderr,
        )
        return 2

    snapshot = build_snapshot(push, reliability)
    try:
        append_snapshot(Path(args.output), snapshot)
    except OSError as error:
        print(
            f"FAIL unable to write metrics snapshot: {type(error).__name__}",
            file=sys.stderr,
        )
        return 2
    print(
        f"OK appended metrics snapshot ts={snapshot['ts']} "
        f"push_fields={len(snapshot['push'])} "
        f"reliability_fields={len(snapshot['reliability'])}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
