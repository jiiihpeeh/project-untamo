import json
import os
import pathlib
import shutil
import sqlite3
import stat
import subprocess
import tempfile
import unittest

_ROOT = pathlib.Path(__file__).resolve().parent
_BACKUP = _ROOT / "backup.sh"
_RESTORE = _ROOT / "restore.sh"
_PRUNE = _ROOT / "prune-backups.sh"
_SCHEDULED = _ROOT / "scheduled-backup.sh"

_MIGRATION_SQL = (
    "ALTER TABLE alarms ADD COLUMN ClientKey TEXT",
    "CREATE UNIQUE INDEX IF NOT EXISTS alarms_user_client_key_index "
    "ON alarms (User, ClientKey) WHERE ClientKey IS NOT NULL",
)


def _create_schema(db_path: pathlib.Path, *, include_client_key: bool = True) -> None:
    conn = sqlite3.connect(db_path)
    conn.executescript(
        """
        CREATE TABLE users (
            ID TEXT PRIMARY KEY, Email TEXT UNIQUE, FirstName TEXT, LastName TEXT,
            ScreenName TEXT, Admin INTEGER, Owner INTEGER, Active INTEGER, Password TEXT
        );
        CREATE TABLE sessions (
            ID TEXT PRIMARY KEY, UserId TEXT, Token TEXT UNIQUE, WsToken TEXT UNIQUE,
            Time INTEGER, WsPair TEXT
        );
        CREATE TABLE devices (
            ID TEXT PRIMARY KEY, DeviceName TEXT, DeviceType TEXT, User TEXT
        );
        CREATE TABLE alarms (
            ID TEXT PRIMARY KEY, Occurrence TEXT, Time TEXT, Weekdays TEXT, Date TEXT,
            Label TEXT, Devices TEXT, Snooze TEXT, Tune TEXT, Active INTEGER, User TEXT,
            Modified INTEGER, Fingerprint TEXT, CloseTask INTEGER, Offline INTEGER
        );
        CREATE TABLE timers (
            ID TEXT PRIMARY KEY, Title TEXT, Laps TEXT, User TEXT, Created INTEGER,
            Kind TEXT, DurationMs INTEGER, RemainingMs INTEGER, Running INTEGER,
            EndsAt INTEGER, Updated INTEGER, Devices TEXT
        );
        CREATE TABLE webColors (
            ID INTEGER PRIMARY KEY AUTOINCREMENT, USER TEXT UNIQUE, WebColors TEXT
        );
        CREATE TABLE push_subscriptions (
            ID INTEGER PRIMARY KEY AUTOINCREMENT, UserID TEXT NOT NULL,
            SessionID TEXT NOT NULL, Provider TEXT NOT NULL, Transport TEXT NOT NULL,
            Endpoint TEXT NOT NULL, UAID TEXT NOT NULL, ChannelID TEXT NOT NULL,
            CreatedAt INTEGER NOT NULL, LastSuccessAt INTEGER NOT NULL,
            FailureCount INTEGER NOT NULL
        );
        CREATE TABLE push_bridge_users (
            UAID TEXT PRIMARY KEY, AppID TEXT NOT NULL, FCMToken TEXT NOT NULL,
            SecretHash TEXT NOT NULL, CreatedAt INTEGER NOT NULL, LastSeenAt INTEGER NOT NULL
        );
        CREATE TABLE push_bridge_channels (
            ChannelID TEXT PRIMARY KEY, UAID TEXT NOT NULL, EndpointToken TEXT NOT NULL,
            CreatedAt INTEGER NOT NULL
        );
        """
    )
    if include_client_key:
        for statement in _MIGRATION_SQL:
            conn.execute(statement)
    conn.commit()
    conn.close()


def _insert_alarm(
    conn: sqlite3.Connection,
    alarm_id: str,
    label: str,
    *,
    client_key: str | None = None,
    include_client_key: bool = True,
) -> None:
    columns = [
        "ID",
        "Occurrence",
        "Time",
        "Weekdays",
        "Date",
        "Label",
        "Devices",
        "Snooze",
        "Tune",
        "Active",
        "User",
        "Modified",
        "Fingerprint",
        "CloseTask",
        "Offline",
    ]
    values = [
        alarm_id,
        "daily",
        "800",
        "0",
        "0",
        label,
        '["device-1"]',
        "[0]",
        "rooster",
        1,
        "user-1",
        1000,
        "device-fingerprint",
        0,
        0,
    ]
    if include_client_key:
        columns.append("ClientKey")
        values.append(client_key)
    placeholders = ", ".join("?" for _ in columns)
    conn.execute(
        f"INSERT INTO alarms ({', '.join(columns)}) VALUES ({placeholders})", values
    )


def _seed_data(db_path: pathlib.Path, *, include_client_key: bool = True) -> None:
    _create_schema(db_path, include_client_key=include_client_key)
    conn = sqlite3.connect(db_path)
    conn.execute(
        "INSERT INTO users VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        ("user-1", "dr@example.com", "D", "R", "DR", 1, 1, 1, "hash"),
    )
    conn.execute(
        "INSERT INTO sessions VALUES (?, ?, ?, ?, ?, ?)",
        ("session-1", "user-1", "session-token", "ws-token", 9999999999999, "ws-pair"),
    )
    conn.execute(
        "INSERT INTO devices VALUES (?, ?, ?, ?)",
        ("device-1", "DR Phone", "Phone", "user-1"),
    )
    _insert_alarm(
        conn,
        "alarm-1",
        "DR Alarm",
        client_key="dr-client-key" if include_client_key else None,
        include_client_key=include_client_key,
    )
    conn.execute(
        "INSERT INTO timers VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        ("timer-1", "DR Timer", "[]", "user-1", 1000, "countdown", 60000, 1000, 1, 9999, 1000, '["device-1"]'),
    )
    conn.execute(
        "INSERT INTO webColors (USER, WebColors) VALUES (?, ?)",
        ("user-1", '{"Custom":{"background":"#123456"}}'),
    )
    conn.execute(
        "INSERT INTO push_subscriptions "
        "(UserID, SessionID, Provider, Transport, Endpoint, UAID, ChannelID, "
        "CreatedAt, LastSuccessAt, FailureCount) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        (
            "user-1",
            "session-1",
            "autopush",
            "fcm",
            "https://push.example.com/wpush/v1/token",
            "uaid-1",
            "channel-1",
            1000,
            2000,
            0,
        ),
    )
    conn.execute(
        "INSERT INTO push_bridge_users VALUES (?, ?, ?, ?, ?, ?)",
        ("uaid-1", "untamo", "fcm-token", "secret-hash", 1000, 2000),
    )
    conn.execute(
        "INSERT INTO push_bridge_channels VALUES (?, ?, ?, ?)",
        ("channel-1", "uaid-1", "endpoint-token", 1000),
    )
    conn.commit()
    conn.close()


def _integrity(db_path: pathlib.Path) -> str:
    conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    try:
        return conn.execute("PRAGMA integrity_check").fetchone()[0]
    finally:
        conn.close()


def _table_names(db_path: pathlib.Path) -> set[str]:
    conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    try:
        return {
            row[0]
            for row in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")
        }
    finally:
        conn.close()


def _columns(db_path: pathlib.Path, table: str) -> set[str]:
    conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    try:
        return {row[1] for row in conn.execute(f"PRAGMA table_info({table})")}
    finally:
        conn.close()


def _row_counts(db_path: pathlib.Path) -> dict[str, int]:
    counts: dict[str, int] = {}
    conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    try:
        for table in sorted(_table_names(db_path)):
            if table.startswith("sqlite_"):
                continue
            counts[table] = conn.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0]
    finally:
        conn.close()
    return counts


def _mode(path: pathlib.Path) -> int:
    return stat.S_IMODE(path.stat().st_mode)


class BackupRestoreTests(unittest.TestCase):
    def setUp(self) -> None:
        self._temp = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self._temp.name)

    def tearDown(self) -> None:
        self._temp.cleanup()

    def _run(self, *args: str, env: dict[str, str] | None = None) -> subprocess.CompletedProcess:
        merged_env = os.environ.copy()
        if env:
            merged_env.update(env)
        return subprocess.run(
            [str(part) for part in args],
            cwd=_ROOT,
            env=merged_env,
            capture_output=True,
            text=True,
        )

    def _backup(self, db_path: pathlib.Path, backup_dir: pathlib.Path) -> pathlib.Path:
        result = self._run(_BACKUP, db_path, backup_dir)
        self.assertEqual(result.returncode, 0, result.stderr)
        return pathlib.Path(result.stdout.strip().splitlines()[-1])

    def test_backup_restore_preserves_data_settings_and_rollback_snapshots(self) -> None:
        data = self.root / "data"
        backups = self.root / "backups"
        data.mkdir()
        backups.mkdir()
        db = data / "untamo.db"
        settings = data / "settings.json"
        _seed_data(db)
        original_settings = {"email": "dr@example.com", "server": "smtp.example.com"}
        settings.write_text(json.dumps(original_settings), encoding="utf-8")

        backup_db = self._backup(db, backups)
        self.assertTrue(backup_db.is_file())
        self.assertEqual(_mode(backup_db), 0o600)
        self.assertEqual(_integrity(backup_db), "ok")
        original_counts = _row_counts(backup_db)
        self.assertEqual(original_counts["alarms"], 1)
        self.assertEqual(original_counts["push_subscriptions"], 1)
        self.assertIn("ClientKey", _columns(backup_db, "alarms"))

        backup_settings = backups / "settings-backup.json"
        shutil.copy2(settings, backup_settings)
        backup_settings.chmod(0o600)

        # Mutate the live state after the backup.
        conn = sqlite3.connect(db)
        conn.execute("DELETE FROM alarms WHERE ID = 'alarm-1'")
        conn.execute("UPDATE users SET Email = 'changed@example.com' WHERE ID = 'user-1'")
        conn.commit()
        conn.close()
        settings.write_text(json.dumps({"email": "changed@example.com"}), encoding="utf-8")

        result = self._run(_RESTORE, backup_db, db, backup_settings, settings)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(_integrity(db), "ok")
        self.assertEqual(_row_counts(db), original_counts)
        self.assertEqual(json.loads(settings.read_text(encoding="utf-8")), original_settings)
        self.assertEqual(_mode(db), 0o600)
        self.assertEqual(_mode(settings), 0o600)

        pre_db = list(data.glob("untamo.db.pre-restore-*"))
        pre_settings = list(data.glob("settings.json.pre-restore-*"))
        self.assertEqual(len(pre_db), 1)
        self.assertEqual(len(pre_settings), 1)
        self.assertEqual(_mode(pre_db[0]), 0o600)
        self.assertEqual(_mode(pre_settings[0]), 0o600)
        self.assertEqual(_row_counts(pre_db[0])["alarms"], 0)
        self.assertEqual(
            json.loads(pre_settings[0].read_text(encoding="utf-8")),
            {"email": "changed@example.com"},
        )

    def test_corrupt_backup_is_rejected_without_touching_target(self) -> None:
        data = self.root / "data"
        data.mkdir()
        db = data / "untamo.db"
        _seed_data(db)
        before_counts = _row_counts(db)
        corrupt = self.root / "corrupt.db"
        corrupt.write_bytes(b"this is not a sqlite database")

        result = self._run(_RESTORE, corrupt, db)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("integrity_check", result.stderr)
        self.assertEqual(_row_counts(db), before_counts)
        self.assertEqual(list(data.glob("untamo.db.pre-restore-*")), [])

    def test_migration_failure_restores_pre_upgrade_backup_then_rolls_forward(self) -> None:
        data = self.root / "data"
        backups = self.root / "backups"
        data.mkdir()
        backups.mkdir()
        live_db = data / "untamo.db"
        _seed_data(live_db, include_client_key=False)
        self.assertNotIn("ClientKey", _columns(live_db, "alarms"))

        pre_upgrade_backup = self._backup(live_db, backups)

        # Simulate an upgraded database with the new migration and new rows.
        conn = sqlite3.connect(live_db)
        for statement in _MIGRATION_SQL:
            conn.execute(statement)
        _insert_alarm(conn, "alarm-2", "Post upgrade", client_key="post-upgrade-key")
        conn.commit()
        conn.close()
        self.assertIn("ClientKey", _columns(live_db, "alarms"))
        self.assertEqual(_row_counts(live_db)["alarms"], 2)

        # Failed upgrade recovery: restore the pre-upgrade backup; the upgraded
        # database is preserved as a pre-restore rollback snapshot.
        result = self._run(_RESTORE, pre_upgrade_backup, live_db)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("ClientKey", _columns(live_db, "alarms"))
        self.assertEqual(_row_counts(live_db)["alarms"], 1)
        pre_restore = list(data.glob("untamo.db.pre-restore-*"))
        self.assertEqual(len(pre_restore), 1)
        self.assertIn("ClientKey", _columns(pre_restore[0], "alarms"))
        self.assertEqual(_row_counts(pre_restore[0])["alarms"], 2)

        # Roll forward again after restoring the matching backup.
        conn = sqlite3.connect(live_db)
        for statement in _MIGRATION_SQL:
            conn.execute(statement)
        conn.execute("SELECT ID, Label, ClientKey FROM alarms").fetchall()
        _insert_alarm(conn, "alarm-2", "Rolled forward", client_key="post-upgrade-key")
        conn.commit()
        conn.close()
        self.assertIn("ClientKey", _columns(live_db, "alarms"))
        self.assertEqual(_row_counts(live_db)["alarms"], 2)
        self.assertEqual(_integrity(live_db), "ok")

    def test_scheduled_backup_prunes_old_files_and_runs_hook(self) -> None:
        data = self.root / "data"
        backups = self.root / "backups"
        data.mkdir()
        backups.mkdir()
        db = data / "untamo.db"
        settings = data / "settings.json"
        _seed_data(db)
        settings.write_text(json.dumps({"email": "scheduled@example.com"}), encoding="utf-8")

        for day in range(1, 6):
            (backups / f"untamo-2024010{day}T000000Z.db").write_bytes(b"old")
            (backups / f"settings-2024010{day}T000000Z.json").write_text("{}", encoding="utf-8")

        hook_output = self.root / "hook.txt"
        hook = (
            'printf "%s\\n%s\\n" "$UNTAMO_BACKUP_DB" "$UNTAMO_BACKUP_SETTINGS" '
            f'> "{hook_output}"'
        )
        result = self._run(
            _SCHEDULED,
            data,
            backups,
            "2",
            env={"UNTAMO_BACKUP_HOOK": hook},
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        new_backup = pathlib.Path(result.stdout.strip().splitlines()[-1])
        self.assertTrue(new_backup.is_file())
        self.assertEqual(_mode(new_backup), 0o600)
        self.assertEqual(_integrity(new_backup), "ok")

        remaining_db = sorted(path.name for path in backups.glob("untamo-*.db"))
        remaining_settings = sorted(path.name for path in backups.glob("settings-*.json"))
        self.assertEqual(len(remaining_db), 2)
        self.assertEqual(len(remaining_settings), 2)
        self.assertIn(new_backup.name, remaining_db)
        self.assertTrue((backups / "untamo-20240105T000000Z.db").is_file())
        self.assertFalse((backups / "untamo-20240101T000000Z.db").exists())
        self.assertTrue((backups / "settings-20240105T000000Z.json").is_file())
        self.assertFalse((backups / "settings-20240101T000000Z.json").exists())

        hook_lines = hook_output.read_text(encoding="utf-8").splitlines()
        self.assertEqual(len(hook_lines), 2)
        self.assertEqual(hook_lines[0], str(new_backup))
        self.assertTrue(pathlib.Path(hook_lines[1]).is_file())
        self.assertEqual(json.loads(pathlib.Path(hook_lines[1]).read_text(encoding="utf-8")), {
            "email": "scheduled@example.com"
        })
        self.assertEqual(_mode(pathlib.Path(hook_lines[1])), 0o600)

    def test_scheduled_backup_failure_skips_prune_and_hook(self) -> None:
        data = self.root / "data"
        backups = self.root / "backups"
        data.mkdir()
        backups.mkdir()
        old_backup = backups / "untamo-20240101T000000Z.db"
        old_backup.write_bytes(b"old")
        hook_output = self.root / "hook.txt"
        hook = f'echo ran > "{hook_output}"'
        result = self._run(
            _SCHEDULED,
            data,
            backups,
            "1",
            env={"UNTAMO_BACKUP_HOOK": hook},
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertTrue(old_backup.is_file(), "failed backup must not prune old backups")
        self.assertFalse(hook_output.exists(), "failed backup must not run the hook")
        self.assertEqual(list(backups.glob("untamo-2024*.db")), [old_backup])

    def test_restore_removes_stale_wal_sidecars(self) -> None:
        data = self.root / "data"
        backups = self.root / "backups"
        data.mkdir()
        backups.mkdir()
        base = self.root / "base.db"
        _seed_data(base)
        backup_db = self._backup(base, backups)

        wal_source = self.root / "wal-source.db"
        _seed_data(wal_source)
        conn = sqlite3.connect(wal_source)
        conn.execute("PRAGMA journal_mode=WAL")
        conn.execute("PRAGMA wal_autocheckpoint=0")
        _insert_alarm(conn, "alarm-wal-only", "WAL only")
        conn.commit()

        target = data / "untamo.db"
        shutil.copy2(wal_source, target)
        for suffix in ("-wal", "-shm"):
            sidecar = pathlib.Path(str(wal_source) + suffix)
            if sidecar.exists():
                shutil.copy2(sidecar, pathlib.Path(str(target) + suffix))
        conn.close()

        result = self._run(_RESTORE, backup_db, target)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(_row_counts(target)["alarms"], 1)
        for suffix in ("-wal", "-shm", "-journal"):
            self.assertFalse(
                pathlib.Path(str(target) + suffix).exists(),
                f"stale {suffix} sidecar survived restore",
            )

    def test_prune_rejects_invalid_keep_count(self) -> None:
        backups = self.root / "backups"
        backups.mkdir()
        self.assertNotEqual(self._run(_PRUNE, backups, "0").returncode, 0)
        self.assertNotEqual(self._run(_PRUNE, backups, "abc").returncode, 0)


if __name__ == "__main__":
    unittest.main()
