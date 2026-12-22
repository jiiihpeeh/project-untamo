# Vendored crates

## `laravel-rust-database` 0.4.0

Vendored only to replace the `rusqlite` SQLite driver with the Turso/libSQL
driver so the backend can use an embedded local database (`sqlite:` / `file:`)
or a networked Turso database (`libsql://` / `http(s)://`) without changing the
Laravel query/model API.

Changes relative to the published crate:

- `Cargo.toml`: `rusqlite` dependency replaced by `libsql` (`core`, `remote`,
  `tls`; default features disabled).
- `src/db/driver/sqlite.rs`: driver implementation rewritten on the async
  `libsql` API inside the existing per-connection worker thread. Local files
  keep WAL/foreign-key/busy-timeout behavior; network URLs use libSQL remote
  connections and accept an `auth_token` / `authToken` query parameter (or the
  `TURSO_AUTH_TOKEN` process environment variable).
- `src/db/driver/options.rs`: `libsql:`, `http:`, `https:` URLs are detected as
  SQLite-dialect connections; `libsql`/`http(s)` targets are passed to the
  driver untouched instead of being resolved as local paths, and `file:` URLs
  map to local SQLite paths.

The crate is MIT licensed (see `LICENSE.md`); it is patched in
`backend/Cargo.toml` with `[patch.crates-io]`.
