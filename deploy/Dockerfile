FROM rust:1-bookworm AS builder

WORKDIR /app/backend
COPY core/ /app/core/
COPY backend/ /app/backend/
RUN cargo build --release

FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl sqlite3 \
    && rm -rf /var/lib/apt/lists/*

RUN useradd --system --uid 10001 --create-home --home-dir /var/lib/untamo untamo

COPY --from=builder /app/backend/target/release/untamo_server /usr/local/bin/untamo_server
COPY deploy/backup.sh deploy/restore.sh deploy/prune-backups.sh deploy/scheduled-backup.sh /usr/local/lib/untamo/
RUN chmod 0755 /usr/local/lib/untamo/*.sh \
    && mkdir -p /var/lib/untamo/storage/app \
    && chown -R untamo:untamo /var/lib/untamo

USER untamo
WORKDIR /var/lib/untamo

ENV SERVER_HOST=0.0.0.0 \
    SERVER_PORT=3001 \
    APP_ENV=production \
    DATABASE_URL=sqlite:///var/lib/untamo/storage/app/untamo.db?mode=rwc

EXPOSE 3001
VOLUME ["/var/lib/untamo"]

HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD curl -fsS http://127.0.0.1:3001/up >/dev/null || exit 1

CMD ["untamo_server"]
