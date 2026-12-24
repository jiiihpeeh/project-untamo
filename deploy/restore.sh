#!/usr/bin/env sh
set -eu

# Restore a local Untamo backup into the service data directory.
# Stop the backend before running this script.
#
# Usage:
#   ./restore.sh <backup-db> <target-db>
#   ./restore.sh <backup-db> <target-db> <backup-settings.json> <target-settings.json>

umask 077

if [ "$#" -ne 2 ] && [ "$#" -ne 4 ]; then
    echo "usage: $0 <backup-db> <target-db> [<backup-settings.json> <target-settings.json>]" >&2
    exit 2
fi

BACKUP_DB="$1"
TARGET_DB="$2"
SETTINGS_BACKUP="${3:-}"
SETTINGS_TARGET="${4:-}"

if [ ! -f "$BACKUP_DB" ]; then
    echo "backup database not found: $BACKUP_DB" >&2
    exit 1
fi
if [ -n "$SETTINGS_BACKUP" ] && [ ! -f "$SETTINGS_BACKUP" ]; then
    echo "backup settings not found: $SETTINGS_BACKUP" >&2
    exit 1
fi

check=""
if command -v sqlite3 >/dev/null 2>&1; then
    if ! check="$(sqlite3 "$BACKUP_DB" 'PRAGMA integrity_check;' 2>/dev/null)"; then
        check="failed"
    fi
elif command -v python3 >/dev/null 2>&1; then
    if ! check="$(DB="$BACKUP_DB" python3 - <<'PY'
import os
import sqlite3

conn = sqlite3.connect(f"file:{os.environ['DB']}?mode=ro", uri=True)
try:
    print(conn.execute("PRAGMA integrity_check").fetchone()[0])
finally:
    conn.close()
PY
)"; then
        check="failed"
    fi
fi
if [ -n "$check" ] && [ "$check" != "ok" ]; then
    echo "backup database failed integrity_check: $BACKUP_DB" >&2
    exit 1
fi

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
TARGET_DIR="$(dirname "$TARGET_DB")"
mkdir -p "$TARGET_DIR"

# Keep a timestamped copy of the current target before replacement, including
# any SQLite WAL/SHM/journal sidecars so the pre-restore state is complete.
if [ -f "$TARGET_DB" ]; then
    PRE_RESTORE="$TARGET_DB.pre-restore-$STAMP"
    cp -p "$TARGET_DB" "$PRE_RESTORE"
    chmod 0600 "$PRE_RESTORE"
    for suffix in -wal -shm -journal; do
        if [ -f "$TARGET_DB$suffix" ]; then
            cp -p "$TARGET_DB$suffix" "$PRE_RESTORE$suffix"
            chmod 0600 "$PRE_RESTORE$suffix"
        fi
    done
fi

TMP_DB="$TARGET_DB.restore-$STAMP.tmp"
cp "$BACKUP_DB" "$TMP_DB"
chmod 0600 "$TMP_DB"
mv "$TMP_DB" "$TARGET_DB"
# A stale WAL from the old database can replay over the restored file.
for suffix in -wal -shm -journal; do
    rm -f "$TARGET_DB$suffix"
done

if [ -n "$SETTINGS_BACKUP" ]; then
    SETTINGS_DIR="$(dirname "$SETTINGS_TARGET")"
    mkdir -p "$SETTINGS_DIR"
    if [ -f "$SETTINGS_TARGET" ]; then
        cp -p "$SETTINGS_TARGET" "$SETTINGS_TARGET.pre-restore-$STAMP"
        chmod 0600 "$SETTINGS_TARGET.pre-restore-$STAMP"
    fi
    TMP_SETTINGS="$SETTINGS_TARGET.restore-$STAMP.tmp"
    cp "$SETTINGS_BACKUP" "$TMP_SETTINGS"
    chmod 0600 "$TMP_SETTINGS"
    mv "$TMP_SETTINGS" "$SETTINGS_TARGET"
fi

echo "Restored $BACKUP_DB -> $TARGET_DB"
if [ -n "$SETTINGS_BACKUP" ]; then
    echo "Restored $SETTINGS_BACKUP -> $SETTINGS_TARGET"
fi

# Ensure the runtime user can read/write the restored files. If running as
# root, the deployment docs require setting ownership to the service user
# (for example: chown -R untamo:untamo /var/lib/untamo/storage/app).
