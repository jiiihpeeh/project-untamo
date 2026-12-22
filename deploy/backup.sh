#!/usr/bin/env sh
set -eu

# Online backup of the local SQLite/libSQL database using the sqlite3 backup
# API. Usage: ./backup.sh /var/lib/untamo/storage/app/untamo.db /backups
DB="${1:-/var/lib/untamo/storage/app/untamo.db}"
DEST_DIR="${2:-/var/backups/untamo}"

if ! command -v sqlite3 >/dev/null 2>&1; then
    echo "sqlite3 is required for online backups" >&2
    exit 1
fi
if [ ! -f "$DB" ]; then
    echo "database not found: $DB" >&2
    exit 1
fi

mkdir -p "$DEST_DIR"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
DEST="$DEST_DIR/untamo-$STAMP.db"
sqlite3 "$DB" ".timeout 5000" ".backup '$DEST'"
chmod 0600 "$DEST"
echo "$DEST"
