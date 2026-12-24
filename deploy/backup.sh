#!/usr/bin/env sh
set -eu

# Online backup of the local SQLite/libSQL database using the sqlite3 backup
# API. Usage: ./backup.sh /var/lib/untamo/storage/app/untamo.db /backups

umask 077

DB="${1:-/var/lib/untamo/storage/app/untamo.db}"
DEST_DIR="${2:-/var/backups/untamo}"

if ! command -v sqlite3 >/dev/null 2>&1 && ! command -v python3 >/dev/null 2>&1; then
    echo "sqlite3 or python3 is required for online backups" >&2
    exit 1
fi
if [ ! -f "$DB" ]; then
    echo "database not found: $DB" >&2
    exit 1
fi

mkdir -p "$DEST_DIR"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
DEST="$DEST_DIR/untamo-$STAMP.db"
if command -v sqlite3 >/dev/null 2>&1; then
    if ! sqlite3 "$DB" ".timeout 5000" ".backup '$DEST'"; then
        rm -f "$DEST"
        echo "sqlite3 backup failed: $DB" >&2
        exit 1
    fi
else
    if ! DB="$DB" DEST="$DEST" python3 - <<'PY'
import os
import sqlite3

source = sqlite3.connect(os.environ["DB"], timeout=5)
dest = sqlite3.connect(os.environ["DEST"])
try:
    source.backup(dest)
finally:
    dest.close()
    source.close()
PY
    then
        rm -f "$DEST"
        echo "python sqlite3 backup failed: $DB" >&2
        exit 1
    fi
fi
chmod 0600 "$DEST"
echo "$DEST"
