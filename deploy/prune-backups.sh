#!/usr/bin/env sh
set -eu

# Keep the newest N database and settings backups in a backup directory.
# Usage: ./prune-backups.sh <backup-dir> [keep-count]

DIR="${1:?usage: $0 <backup-dir> [keep-count]}"
KEEP="${2:-14}"

case "$KEEP" in
    ''|*[!0-9]*)
        echo "keep-count must be a positive integer" >&2
        exit 2
        ;;
esac
if [ "$KEEP" -lt 1 ]; then
    echo "keep-count must be greater than zero" >&2
    exit 2
fi
if [ ! -d "$DIR" ]; then
    echo "backup directory not found: $DIR" >&2
    exit 1
fi

prune_pattern() {
    pattern="$1"
    find "$DIR" -maxdepth 1 -type f -name "$pattern" -print |
        LC_ALL=C sort -r |
        awk -v keep="$KEEP" 'NR > keep { print }' |
        while IFS= read -r file; do
            rm -f -- "$file"
            echo "pruned $file"
        done
}

prune_pattern 'untamo-*.db'
prune_pattern 'settings-*.json'
