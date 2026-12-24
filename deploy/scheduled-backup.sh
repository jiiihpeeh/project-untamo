#!/usr/bin/env sh
set -eu

# Scheduled backup wrapper: database snapshot, settings snapshot, retention
# pruning, and an optional hook for encryption/offsite copy.
#
# Usage: ./scheduled-backup.sh [data-dir] [backup-dir] [keep-count]
# Optional env:
#   UNTAMO_BACKUP_HOOK   shell command run after backup; receives
#                        UNTAMO_BACKUP_DB and UNTAMO_BACKUP_SETTINGS paths.

umask 077

DATA_DIR="${1:-/var/lib/untamo/storage/app}"
BACKUP_DIR="${2:-/var/backups/untamo}"
KEEP="${3:-14}"
SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
DB="${UNTAMO_DB_PATH:-$DATA_DIR/untamo.db}"
SETTINGS="${UNTAMO_SETTINGS_PATH:-$DATA_DIR/settings.json}"

mkdir -p "$BACKUP_DIR"

SETTINGS_BACKUP=""
if [ -f "$SETTINGS" ]; then
    STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
    SETTINGS_BACKUP="$BACKUP_DIR/settings-$STAMP.json"
    cp -p "$SETTINGS" "$SETTINGS_BACKUP"
    chmod 0600 "$SETTINGS_BACKUP"
fi

DB_BACKUP_FILE="$BACKUP_DIR/.untamo-backup-output.$$"
trap 'rm -f "$DB_BACKUP_FILE"' EXIT HUP INT TERM
if ! "$SCRIPT_DIR/backup.sh" "$DB" "$BACKUP_DIR" > "$DB_BACKUP_FILE"; then
    echo "database backup failed; skipping prune and hook" >&2
    exit 1
fi
DB_BACKUP="$(tail -n 1 "$DB_BACKUP_FILE")"
rm -f "$DB_BACKUP_FILE"
if [ -z "$DB_BACKUP" ] || [ ! -f "$DB_BACKUP" ]; then
    echo "database backup did not produce a backup file; skipping prune and hook" >&2
    exit 1
fi
"$SCRIPT_DIR/prune-backups.sh" "$BACKUP_DIR" "$KEEP"

if [ -n "${UNTAMO_BACKUP_HOOK:-}" ]; then
    UNTAMO_BACKUP_DB="$DB_BACKUP" \
        UNTAMO_BACKUP_SETTINGS="$SETTINGS_BACKUP" \
        sh -c "$UNTAMO_BACKUP_HOOK"
fi

echo "$DB_BACKUP"
