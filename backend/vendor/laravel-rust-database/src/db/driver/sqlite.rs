//! SQLite-compatible driver built on `libsql` (Turso) with one dedicated worker thread per
//! connection and cancellation on future drop. The same driver handles local embedded files /
//! in-memory databases and networked Turso/libSQL databases.

use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use futures_util::stream::BoxStream;
use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use libsql::{Builder as LibsqlBuilder, Connection as LibsqlConnection, Database as LibsqlDatabase, Row as LibsqlRow, Rows as LibsqlRows, Value as LibsqlValue};
use tokio::runtime::Runtime;
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::config::database::{SqliteJournalMode, SqliteOptions, SqliteSynchronous};
use crate::db::Value;
use crate::numeric::Decimal;

use super::error::{DatabaseError, ErrorKind, ServerError, classify_sqlite};
use super::{DriverResult, DriverRow, LastInsertId};

const STREAM_BATCH_SIZE: usize = 64;

type SqliteResultSet = (Vec<SqliteRow>, DriverResult);

enum Command {
    Ping {
        reply: oneshot::Sender<Result<(), DatabaseError>>,
    },
    IsAutocommit {
        reply: oneshot::Sender<Result<bool, DatabaseError>>,
    },
    ExecuteSimple {
        sql: String,
        reply: oneshot::Sender<Result<DriverResult, DatabaseError>>,
    },
    ColumnNames {
        sql: String,
        reply: oneshot::Sender<Result<Vec<String>, DatabaseError>>,
    },
    QueryAll {
        sql: String,
        params: Vec<LibsqlValue>,
        reply: oneshot::Sender<Result<Vec<SqliteRow>, DatabaseError>>,
    },
    QueryOne {
        sql: String,
        params: Vec<LibsqlValue>,
        reply: oneshot::Sender<Result<Option<SqliteRow>, DatabaseError>>,
    },
    Execute {
        sql: String,
        params: Vec<LibsqlValue>,
        reply: oneshot::Sender<Result<DriverResult, DatabaseError>>,
    },
    Returning {
        sql: String,
        params: Vec<LibsqlValue>,
        limit: usize,
        reply: oneshot::Sender<Result<(Vec<SqliteRow>, bool), DatabaseError>>,
    },
    QueryResultSets {
        sql: String,
        params: Vec<LibsqlValue>,
        reply: oneshot::Sender<Result<Vec<SqliteResultSet>, DatabaseError>>,
    },
    Stream {
        sql: String,
        params: Vec<LibsqlValue>,
        tx: tokio::sync::mpsc::Sender<Result<Vec<SqliteRow>, DatabaseError>>,
    },
    Close,
}

pub(crate) struct SqliteConn {
    tx: Option<mpsc::Sender<Command>>,
    interrupt: Arc<LibsqlConnection>,
    closed: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    read_only: bool,
}

struct CancelGuard<'a> {
    conn: &'a LibsqlConnection,
    armed: bool,
}

impl<'a> CancelGuard<'a> {
    const fn new(conn: &'a LibsqlConnection) -> Self {
        Self { conn, armed: true }
    }

    const fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for CancelGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = self.conn.interrupt();
        }
    }
}

impl SqliteConn {
    pub(crate) async fn connect(
        options: &SqliteOptions,
        deadline: tokio::time::Instant,
    ) -> Result<Self, DatabaseError> {
        let read_only = options.read_only;
        let options = options.clone();
        let (init_tx, init_rx) = oneshot::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel::<Command>();
        let closed = Arc::new(AtomicBool::new(false));
        let worker_closed = Arc::clone(&closed);

        let worker = std::thread::Builder::new()
            .name("laravel-turso".into())
            .spawn(move || {
                let opened = match open_libsql(&options) {
                    Ok(opened) => opened,
                    Err(error) => {
                        worker_closed.store(true, Ordering::Release);
                        let _ = init_tx.send(Err(error));
                        return;
                    }
                };
                let interrupt = opened.conn.clone();
                if init_tx.send(Ok(interrupt)).is_err() {
                    worker_closed.store(true, Ordering::Release);
                    return;
                }
                worker_loop(&opened, &cmd_rx);
                worker_closed.store(true, Ordering::Release);
            })
            .map_err(DatabaseError::Io)?;

        let interrupt = match tokio::time::timeout_at(deadline, init_rx).await {
            Ok(Ok(Ok(interrupt))) => interrupt,
            Ok(Ok(Err(error))) => {
                let _ = worker.join();
                return Err(error);
            }
            Ok(Err(_)) => {
                let _ = worker.join();
                return Err(DatabaseError::Protocol(
                    "Turso worker thread terminated during connect".into(),
                ));
            }
            Err(_) => {
                drop(cmd_tx);
                return Err(DatabaseError::PoolTimedOut);
            }
        };

        Ok(Self {
            tx: Some(cmd_tx),
            interrupt: Arc::new(interrupt),
            closed,
            worker: Some(worker),
            read_only,
        })
    }

    pub(crate) const fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire) || self.tx.is_none()
    }

    pub(crate) async fn ping(&mut self) -> Result<(), DatabaseError> {
        self.request(|reply| Command::Ping { reply }).await
    }

    pub(crate) async fn is_autocommit(&mut self) -> Result<bool, DatabaseError> {
        self.request(|reply| Command::IsAutocommit { reply }).await
    }

    /// Closes the connection deterministically and waits for the worker thread to exit so local
    /// WAL / SHM files are checkpointed and removed before returning.
    pub(crate) async fn close(mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Command::Close);
        }
        if let Some(worker) = self.worker.take() {
            let _ = tokio::task::spawn_blocking(move || {
                let _ = worker.join();
            })
            .await;
        }
    }

    pub(crate) async fn execute_simple(&mut self, sql: &str) -> Result<DriverResult, DatabaseError> {
        let sql = sql.to_owned();
        self.request(|reply| Command::ExecuteSimple { sql, reply }).await
    }

    pub(crate) async fn column_names(&mut self, sql: &str) -> Result<Vec<String>, DatabaseError> {
        let sql = sql.to_owned();
        self.request(|reply| Command::ColumnNames { sql, reply }).await
    }

    pub(crate) async fn query_all(
        &mut self,
        sql: &str,
        params: &[Value<'static>],
        time_precision: u8,
        _persistent: bool,
    ) -> Result<Vec<SqliteRow>, DatabaseError> {
        let encoded = encode_params(params, time_precision)?;
        let sql = sql.to_owned();
        self.request(|reply| Command::QueryAll {
            sql,
            params: encoded,
            reply,
        })
        .await
    }

    pub(crate) async fn query_one(
        &mut self,
        sql: &str,
        params: &[Value<'static>],
        time_precision: u8,
        _persistent: bool,
    ) -> Result<Option<SqliteRow>, DatabaseError> {
        let encoded = encode_params(params, time_precision)?;
        let sql = sql.to_owned();
        self.request(|reply| Command::QueryOne {
            sql,
            params: encoded,
            reply,
        })
        .await
    }

    pub(crate) async fn execute(
        &mut self,
        sql: &str,
        params: &[Value<'static>],
        time_precision: u8,
        _persistent: bool,
    ) -> Result<DriverResult, DatabaseError> {
        let encoded = encode_params(params, time_precision)?;
        let sql = sql.to_owned();
        self.request(|reply| Command::Execute {
            sql,
            params: encoded,
            reply,
        })
        .await
    }

    pub(crate) async fn returning(
        &mut self,
        sql: &str,
        params: &[Value<'static>],
        time_precision: u8,
        limit: usize,
    ) -> Result<(Vec<SqliteRow>, bool), DatabaseError> {
        let encoded = encode_params(params, time_precision)?;
        let sql = sql.to_owned();
        self.request(|reply| Command::Returning {
            sql,
            params: encoded,
            limit,
            reply,
        })
        .await
    }

    pub(crate) async fn query_result_sets(
        &mut self,
        sql: &str,
        params: &[Value<'static>],
        time_precision: u8,
    ) -> Result<Vec<SqliteResultSet>, DatabaseError> {
        let encoded = encode_params(params, time_precision)?;
        let sql = sql.to_owned();
        self.request(|reply| Command::QueryResultSets {
            sql,
            params: encoded,
            reply,
        })
        .await
    }

    pub(crate) async fn query_stream<'a>(
        &'a mut self,
        sql: &'a str,
        params: &'a [Value<'static>],
        time_precision: u8,
    ) -> Result<BoxStream<'a, Result<DriverRow, DatabaseError>>, DatabaseError> {
        let encoded = encode_params(params, time_precision)?;
        let (batch_tx, batch_rx) = tokio::sync::mpsc::channel(4);
        let Some(tx) = self.tx.as_ref() else {
            return Err(DatabaseError::Protocol("Turso connection is closed".into()));
        };
        tx.send(Command::Stream {
            sql: sql.to_owned(),
            params: encoded,
            tx: batch_tx,
        })
        .map_err(|_| DatabaseError::Protocol("Turso worker thread terminated unexpectedly".into()))?;

        let interrupt = Arc::clone(&self.interrupt);
        struct StreamState {
            rx: tokio::sync::mpsc::Receiver<Result<Vec<SqliteRow>, DatabaseError>>,
            buffer: std::vec::IntoIter<SqliteRow>,
            interrupt: Arc<LibsqlConnection>,
            finished: bool,
        }
        impl Drop for StreamState {
            fn drop(&mut self) {
                if !self.finished {
                    let _ = self.interrupt.interrupt();
                }
            }
        }

        let state = StreamState {
            rx: batch_rx,
            buffer: Vec::new().into_iter(),
            interrupt,
            finished: false,
        };

        let stream = futures_util::stream::unfold(state, |mut state| async move {
            loop {
                if let Some(row) = state.buffer.next() {
                    return Some((Ok(DriverRow::Sqlite(row)), state));
                }
                match state.rx.recv().await {
                    Some(Ok(batch)) => {
                        state.buffer = batch.into_iter();
                    }
                    Some(Err(error)) => {
                        state.finished = true;
                        return Some((Err(error), state));
                    }
                    None => {
                        state.finished = true;
                        drop(state);
                        return None;
                    }
                }
            }
        });

        Ok(Box::pin(stream))
    }

    async fn request<T>(
        &mut self,
        make_cmd: impl FnOnce(oneshot::Sender<Result<T, DatabaseError>>) -> Command,
    ) -> Result<T, DatabaseError> {
        let Some(tx) = self.tx.as_ref() else {
            return Err(DatabaseError::Protocol("Turso connection is closed".into()));
        };
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(make_cmd(reply_tx))
            .map_err(|_| DatabaseError::Protocol("Turso worker thread terminated unexpectedly".into()))?;

        let mut guard = CancelGuard::new(&self.interrupt);
        let reply = reply_rx.await;
        guard.disarm();

        match reply {
            Ok(result) => result,
            Err(_) => Err(DatabaseError::Protocol(
                "Turso worker thread panicked or closed without replying".into(),
            )),
        }
    }
}

impl Drop for SqliteConn {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Command::Close);
        }
    }
}

struct Opened {
    rt: Runtime,
    _db: LibsqlDatabase,
    conn: LibsqlConnection,
}

fn open_libsql(options: &SqliteOptions) -> Result<Opened, DatabaseError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(DatabaseError::Io)?;
    let filename = options.filename.to_string_lossy();
    let remote = parse_remote_target(&filename);
    let db = rt
        .block_on(async {
            match &remote {
                Some((url, token)) => LibsqlBuilder::new_remote(url.clone(), token.clone()).build().await,
                None => LibsqlBuilder::new_local(&options.filename).build().await,
            }
        })
        .map_err(map_libsql_error)?;
    let conn = db.connect().map_err(map_libsql_error)?;

    if remote.is_none() {
        let in_memory = options.in_memory || options.filename == Path::new(":memory:");
        let busy: Duration = options.busy_timeout.into();
        conn.busy_timeout(busy).map_err(map_libsql_error)?;

        let mut pragmas = String::new();
        pragmas.push_str(if options.foreign_keys {
            "PRAGMA foreign_keys = ON;"
        } else {
            "PRAGMA foreign_keys = OFF;"
        });
        if options.read_only {
            pragmas.push_str("PRAGMA query_only = ON;");
        }
        if let Some(mode) = options
            .journal_mode
            .or_else(|| (!options.read_only && !in_memory).then_some(SqliteJournalMode::Wal))
        {
            pragmas.push_str("PRAGMA journal_mode = ");
            pragmas.push_str(mode.as_str());
            pragmas.push(';');
        }
        let sync_mode = options.synchronous.unwrap_or(SqliteSynchronous::Normal);
        pragmas.push_str("PRAGMA synchronous = ");
        pragmas.push_str(sync_mode.as_str());
        pragmas.push(';');

        rt.block_on(conn.execute_batch(&pragmas))
            .map_err(map_libsql_error)?;
    }

    Ok(Opened { rt, _db: db, conn })
}

fn parse_remote_target(filename: &str) -> Option<(String, String)> {
    if !(filename.starts_with("libsql://")
        || filename.starts_with("https://")
        || filename.starts_with("http://"))
    {
        return None;
    }
    let mut url = url::Url::parse(filename).ok()?;
    let mut token = None;
    let mut kept = Vec::new();
    for (key, value) in url.query_pairs() {
        if matches!(key.as_ref(), "auth_token" | "authToken" | "token") {
            token = Some(value.into_owned());
        } else {
            kept.push((key.into_owned(), value.into_owned()));
        }
    }
    url.set_query(None);
    if !kept.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (key, value) in kept {
            pairs.append_pair(&key, &value);
        }
    }
    let token = token
        .or_else(|| std::env::var("TURSO_AUTH_TOKEN").ok())
        .unwrap_or_default();
    Some((url.to_string(), token))
}

fn worker_loop(opened: &Opened, rx: &mpsc::Receiver<Command>) {
    let Opened { rt, conn, .. } = opened;
    while let Ok(command) = rx.recv() {
        match command {
            Command::Ping { reply } => {
                let res = rt
                    .block_on(conn.query("SELECT 1", ()))
                    .map(|_| ())
                    .map_err(map_libsql_error);
                let _ = reply.send(res);
            }
            Command::IsAutocommit { reply } => {
                let _ = reply.send(Ok(conn.is_autocommit()));
            }
            Command::ExecuteSimple { sql, reply } => {
                let res = (|| {
                    let before = conn.total_changes();
                    rt.block_on(conn.execute_batch(&sql))
                        .map_err(map_libsql_error)?;
                    let affected = conn.total_changes().saturating_sub(before);
                    Ok(DriverResult {
                        rows_affected: affected,
                        last_insert_id: Some(LastInsertId::Signed(conn.last_insert_rowid())),
                    })
                })();
                let _ = reply.send(res);
            }
            Command::ColumnNames { sql, reply } => {
                let res = (|| {
                    let stmt = rt.block_on(conn.prepare(&sql)).map_err(map_libsql_error)?;
                    Ok(stmt.columns().into_iter().map(|column| column.name().to_owned()).collect())
                })();
                let _ = reply.send(res);
            }
            Command::QueryAll { sql, params, reply } => {
                let res = run_query_all(rt, conn, &sql, params);
                let _ = reply.send(res);
            }
            Command::QueryOne { sql, params, reply } => {
                let res = run_query_one(rt, conn, &sql, params);
                let _ = reply.send(res);
            }
            Command::Execute { sql, params, reply } => {
                let res = run_execute(rt, conn, &sql, params);
                let _ = reply.send(res);
            }
            Command::Returning {
                sql,
                params,
                limit,
                reply,
            } => {
                let res = run_returning(rt, conn, &sql, params, limit);
                let _ = reply.send(res);
            }
            Command::QueryResultSets { sql, params, reply } => {
                let res = run_result_sets(rt, conn, &sql, params);
                let _ = reply.send(res);
            }
            Command::Stream { sql, params, tx } => {
                run_stream(rt, conn, &sql, params, &tx);
            }
            Command::Close => break,
        }
    }
}

fn columns_from_rows(rows: &LibsqlRows) -> Arc<[String]> {
    let count = rows.column_count();
    let mut columns = Vec::with_capacity(count.max(0) as usize);
    for index in 0..count {
        columns.push(
            rows.column_name(index)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("column{index}")),
        );
    }
    columns.into()
}

fn columns_from_row(row: &LibsqlRow) -> Arc<[String]> {
    let count = row.column_count();
    let mut columns = Vec::with_capacity(count.max(0) as usize);
    for index in 0..count {
        columns.push(
            row.column_name(index)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("column{index}")),
        );
    }
    columns.into()
}

fn extract_row(row: &LibsqlRow, columns: Arc<[String]>) -> Result<SqliteRow, DatabaseError> {
    let mut values = Vec::with_capacity(columns.len());
    for index in 0..columns.len() {
        let cell = match row.get_value(index as i32).map_err(map_libsql_error)? {
            LibsqlValue::Null => SqliteCell::Null,
            LibsqlValue::Integer(n) => SqliteCell::Integer(n),
            LibsqlValue::Real(v) => SqliteCell::Real(v),
            LibsqlValue::Text(text) => SqliteCell::Text(text),
            LibsqlValue::Blob(bytes) => SqliteCell::Blob(bytes),
        };
        values.push(cell);
    }
    Ok(SqliteRow { columns, values })
}

fn run_query_all(
    rt: &Runtime,
    conn: &LibsqlConnection,
    sql: &str,
    params: Vec<LibsqlValue>,
) -> Result<Vec<SqliteRow>, DatabaseError> {
    let mut rows = rt
        .block_on(conn.query(sql, params))
        .map_err(map_libsql_error)?;
    let columns = columns_from_rows(&rows);
    let mut out = Vec::new();
    while let Some(row) = rt.block_on(rows.next()).map_err(map_libsql_error)? {
        out.push(extract_row(&row, Arc::clone(&columns))?);
    }
    Ok(out)
}

fn run_query_one(
    rt: &Runtime,
    conn: &LibsqlConnection,
    sql: &str,
    params: Vec<LibsqlValue>,
) -> Result<Option<SqliteRow>, DatabaseError> {
    let mut rows = rt
        .block_on(conn.query(sql, params))
        .map_err(map_libsql_error)?;
    let Some(row) = rt.block_on(rows.next()).map_err(map_libsql_error)? else {
        return Ok(None);
    };
    Ok(Some(extract_row(&row, columns_from_row(&row))?))
}

fn run_execute(
    rt: &Runtime,
    conn: &LibsqlConnection,
    sql: &str,
    params: Vec<LibsqlValue>,
) -> Result<DriverResult, DatabaseError> {
    let affected = rt
        .block_on(conn.execute(sql, params))
        .map_err(map_libsql_error)?;
    Ok(DriverResult {
        rows_affected: affected,
        last_insert_id: Some(LastInsertId::Signed(conn.last_insert_rowid())),
    })
}

fn run_returning(
    rt: &Runtime,
    conn: &LibsqlConnection,
    sql: &str,
    params: Vec<LibsqlValue>,
    limit: usize,
) -> Result<(Vec<SqliteRow>, bool), DatabaseError> {
    let before = conn.total_changes();
    let mut rows = rt
        .block_on(conn.query(sql, params))
        .map_err(map_libsql_error)?;
    let columns = columns_from_rows(&rows);
    let mut out = Vec::new();
    let mut any = false;
    while let Some(row) = rt.block_on(rows.next()).map_err(map_libsql_error)? {
        any = true;
        if out.len() < limit {
            out.push(extract_row(&row, Arc::clone(&columns))?);
        }
    }
    let modified = any || conn.total_changes() > before;
    Ok((out, modified))
}

fn run_result_sets(
    rt: &Runtime,
    conn: &LibsqlConnection,
    sql: &str,
    params: Vec<LibsqlValue>,
) -> Result<Vec<SqliteResultSet>, DatabaseError> {
    if !params.is_empty() {
        return Err(DatabaseError::Encode(
            "multi-result-set queries with bindings are not supported by the Turso driver".into(),
        ));
    }
    let mut batch = rt
        .block_on(conn.execute_batch(sql))
        .map_err(map_libsql_error)?;
    let mut sets = Vec::new();
    while let Some(maybe_rows) = batch.next_stmt_row() {
        let mut set = Vec::new();
        if let Some(mut rows) = maybe_rows {
            let columns = columns_from_rows(&rows);
            while let Some(row) = rt.block_on(rows.next()).map_err(map_libsql_error)? {
                set.push(extract_row(&row, Arc::clone(&columns))?);
            }
        }
        let result = DriverResult {
            rows_affected: set.len() as u64,
            last_insert_id: Some(LastInsertId::Signed(conn.last_insert_rowid())),
        };
        sets.push((set, result));
    }
    Ok(sets)
}

fn run_stream(
    rt: &Runtime,
    conn: &LibsqlConnection,
    sql: &str,
    params: Vec<LibsqlValue>,
    tx: &tokio::sync::mpsc::Sender<Result<Vec<SqliteRow>, DatabaseError>>,
) {
    let mut rows = match rt.block_on(conn.query(sql, params)) {
        Ok(rows) => rows,
        Err(error) => {
            let _ = tx.blocking_send(Err(map_libsql_error(error)));
            return;
        }
    };
    let columns = columns_from_rows(&rows);
    let mut batch = Vec::with_capacity(STREAM_BATCH_SIZE);
    loop {
        match rt.block_on(rows.next()) {
            Ok(Some(row)) => match extract_row(&row, Arc::clone(&columns)) {
                Ok(extracted) => batch.push(extracted),
                Err(error) => {
                    let _ = tx.blocking_send(Err(error));
                    return;
                }
            },
            Ok(None) => {
                if !batch.is_empty() {
                    let _ = tx.blocking_send(Ok(batch));
                }
                return;
            }
            Err(error) => {
                if !batch.is_empty() && tx.blocking_send(Ok(batch)).is_err() {
                    return;
                }
                let _ = tx.blocking_send(Err(map_libsql_error(error)));
                return;
            }
        }
        if batch.len() >= STREAM_BATCH_SIZE {
            let to_send = std::mem::replace(&mut batch, Vec::with_capacity(STREAM_BATCH_SIZE));
            if tx.blocking_send(Ok(to_send)).is_err() {
                return;
            }
        }
    }
}

fn map_libsql_error(error: libsql::Error) -> DatabaseError {
    match error {
        libsql::Error::SqliteFailure(code, message) => DatabaseError::Database(ServerError {
            message,
            code: Some(code.to_string()),
            mysql_errno: None,
            constraint: None,
            routine: None,
            kind: classify_sqlite(code),
        }),
        libsql::Error::RemoteSqliteFailure(code, extended, message) => {
            let selected = if extended != 0 { extended } else { code };
            DatabaseError::Database(ServerError {
                message,
                code: Some(selected.to_string()),
                mysql_errno: None,
                constraint: None,
                routine: None,
                kind: classify_sqlite(selected),
            })
        }
        libsql::Error::ConnectionFailed(message) => {
            DatabaseError::Protocol(format!("failed to connect to Turso database: {message}"))
        }
        other => DatabaseError::Database(ServerError {
            message: other.to_string(),
            code: None,
            mysql_errno: None,
            constraint: None,
            routine: None,
            kind: ErrorKind::Other,
        }),
    }
}

fn encode_params(
    params: &[Value<'static>],
    time_precision: u8,
) -> Result<Vec<LibsqlValue>, DatabaseError> {
    let mut out = Vec::with_capacity(params.len());
    for value in params {
        if value.is_null() {
            out.push(LibsqlValue::Null);
            continue;
        }
        let param = match value {
            Value::Boolean(Some(b)) => LibsqlValue::Integer(i64::from(*b)),
            Value::SmallInteger(Some(n)) => LibsqlValue::Integer(i64::from(*n)),
            Value::Integer(Some(n)) => LibsqlValue::Integer(i64::from(*n)),
            Value::BigInteger(Some(n)) => LibsqlValue::Integer(*n),
            Value::UnsignedInteger(Some(n)) => {
                let signed = i64::try_from(*n)
                    .map_err(|_| DatabaseError::Encode(format!("unsigned integer {n} exceeds i64::MAX")))?;
                LibsqlValue::Integer(signed)
            }
            Value::Real(Some(v)) => LibsqlValue::Real(f64::from(*v)),
            Value::Double(Some(v)) => LibsqlValue::Real(*v),
            Value::Text(Some(text)) => LibsqlValue::Text(text.clone().into_owned()),
            Value::Binary(Some(bytes)) => LibsqlValue::Blob(bytes.clone().into_owned()),
            Value::Date(Some(date)) => {
                LibsqlValue::Text(crate::db::temporal::sqlite::date(*date))
            }
            Value::Time(Some(time)) => {
                LibsqlValue::Text(crate::db::temporal::sqlite::time(*time, time_precision))
            }
            Value::DateTime(Some(dt)) => {
                LibsqlValue::Text(crate::db::temporal::sqlite::datetime(*dt, time_precision))
            }
            Value::Timestamp(Some(ts)) => {
                LibsqlValue::Text(crate::db::temporal::sqlite::timestamp(*ts, time_precision))
            }
            Value::Decimal(Some(decimal)) => LibsqlValue::Text(decimal.to_string()),
            Value::Json(Some(encoded)) => {
                let payload = encoded
                    .0
                    .as_ref()
                    .map_err(|error| DatabaseError::Encode(error.to_string()))?;
                LibsqlValue::Text(payload.to_json_string())
            }
            Value::Uuid(Some(uuid)) => LibsqlValue::Text(uuid.to_string()),
            Value::Ulid(Some(ulid)) => LibsqlValue::Text(ulid.to_string()),
            Value::Vector(Some(_)) => {
                return Err(DatabaseError::Encode("SQLite doesn't support vector bindings".into()));
            }
            _ => unreachable!("null values handled above"),
        };
        out.push(param);
    }
    Ok(out)
}


#[derive(Clone, Debug)]
pub(crate) enum SqliteCell {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

#[derive(Clone)]
pub(crate) struct SqliteRow {
    columns: Arc<[String]>,
    values: Vec<SqliteCell>,
}

impl fmt::Debug for SqliteRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SqliteRow")
            .field("columns", &self.columns)
            .finish_non_exhaustive()
    }
}

impl SqliteRow {
    pub(crate) fn len(&self) -> usize {
        self.values.len()
    }

    pub(crate) fn column_names(&self) -> Vec<&str> {
        self.columns.iter().map(String::as_str).collect()
    }

    pub(crate) fn column_index(&self, name: &str) -> Result<usize, DatabaseError> {
        if let Some(pos) = self.columns.iter().position(|c| c == name) {
            return Ok(pos);
        }
        Err(DatabaseError::ColumnNotFound(name.to_owned()))
    }

    pub(crate) fn check_position(&self, index: usize) -> Result<usize, DatabaseError> {
        if index < self.values.len() {
            Ok(index)
        } else {
            Err(DatabaseError::ColumnNotFound(index.to_string()))
        }
    }

    pub(crate) fn is_null(&self, index: usize) -> Result<bool, DatabaseError> {
        match self.values.get(index) {
            Some(SqliteCell::Null) => Ok(true),
            Some(_) => Ok(false),
            None => Err(DatabaseError::ColumnNotFound(index.to_string())),
        }
    }

    pub(crate) fn cell(&self, index: usize) -> crate::Result<&SqliteCell> {
        match self.values.get(index) {
            Some(SqliteCell::Null) => Err(crate::error::fail("unexpected null value")),
            Some(cell) => Ok(cell),
            None => Err(DatabaseError::ColumnNotFound(index.to_string()).into()),
        }
    }

    pub(crate) fn decode_bool(&self, index: usize) -> crate::Result<bool> {
        match self.cell(index)? {
            SqliteCell::Integer(n) => Ok(*n != 0),
            other => Err(sqlite_type_mismatch("bool", other)),
        }
    }

    pub(crate) fn decode_i64(&self, index: usize) -> crate::Result<i64> {
        match self.cell(index)? {
            SqliteCell::Integer(n) => Ok(*n),
            other => Err(sqlite_type_mismatch("i64", other)),
        }
    }

    pub(crate) fn decode_f32(&self, index: usize) -> crate::Result<f32> {
        match self.cell(index)? {
            SqliteCell::Real(v) => Ok(*v as f32),
            SqliteCell::Integer(n) => Ok(*n as f32),
            other => Err(sqlite_type_mismatch("f32", other)),
        }
    }

    pub(crate) fn decode_f64(&self, index: usize) -> crate::Result<f64> {
        match self.cell(index)? {
            SqliteCell::Real(v) => Ok(*v),
            SqliteCell::Integer(n) => Ok(*n as f64),
            other => Err(sqlite_type_mismatch("f64", other)),
        }
    }

    pub(crate) fn decode_string(&self, index: usize) -> crate::Result<String> {
        match self.cell(index)? {
            SqliteCell::Text(text) => Ok(text.clone()),
            other => Err(sqlite_type_mismatch("String", other)),
        }
    }

    pub(crate) fn decode_bytes(&self, index: usize) -> crate::Result<Vec<u8>> {
        match self.cell(index)? {
            SqliteCell::Blob(bytes) => Ok(bytes.clone()),
            SqliteCell::Text(text) => Ok(text.as_bytes().to_vec()),
            other => Err(sqlite_type_mismatch("Vec<u8>", other)),
        }
    }

    pub(crate) fn decode_json<T: serde::de::DeserializeOwned>(&self, index: usize) -> crate::Result<T> {
        match self.cell(index)? {
            SqliteCell::Text(text) => Ok(serde_json::from_str(text)?),
            SqliteCell::Blob(bytes) => Ok(serde_json::from_slice(bytes)?),
            other => Err(sqlite_type_mismatch("Json", other)),
        }
    }

    pub(crate) fn decode_uuid(&self, index: usize) -> crate::Result<Uuid> {
        Ok(self.decode_string(index)?.parse()?)
    }

    pub(crate) fn decode_decimal(&self, index: usize) -> crate::Result<Decimal> {
        match self.cell(index)? {
            SqliteCell::Integer(n) => Ok((*n).into()),
            // A `decimal` column has numeric affinity, so SQLite stores a fraction as a float.
            // Rounding to 15 significant digits strips SQL float noise regardless of SQLite version.
            SqliteCell::Real(v) => Ok(format!("{v:.14e}").parse::<Decimal>()?.normalized()),
            SqliteCell::Text(text) => Ok(text.parse()?),
            other => Err(sqlite_type_mismatch("Decimal", other)),
        }
    }

    pub(crate) fn decode_date(&self, index: usize) -> crate::Result<Date> {
        crate::db::temporal::sqlite::decode_date(self, index)
    }

    pub(crate) fn decode_time(&self, index: usize) -> crate::Result<Time> {
        crate::db::temporal::sqlite::decode_time(self, index)
    }

    pub(crate) fn decode_datetime(&self, index: usize) -> crate::Result<DateTime> {
        crate::db::temporal::sqlite::decode_datetime(self, index)
    }

    pub(crate) fn decode_timestamp(&self, index: usize) -> crate::Result<Timestamp> {
        crate::db::temporal::sqlite::decode_timestamp(self, index)
    }

    pub(crate) fn value(&self, index: usize) -> crate::Result<Value<'static>> {
        match self.values.get(index) {
            Some(SqliteCell::Null) => Ok(Value::Text(None)),
            Some(SqliteCell::Integer(n)) => Ok((*n).into()),
            Some(SqliteCell::Real(v)) => Ok((*v).into()),
            Some(SqliteCell::Text(text)) => Ok(text.clone().into()),
            Some(SqliteCell::Blob(bytes)) => Ok(bytes.clone().into()),
            None => Err(DatabaseError::ColumnNotFound(index.to_string()).into()),
        }
    }
}

fn sqlite_type_mismatch(expected: &str, actual: &SqliteCell) -> crate::Error {
    let kind = match actual {
        SqliteCell::Null => "NULL",
        SqliteCell::Integer(_) => "INTEGER",
        SqliteCell::Real(_) => "REAL",
        SqliteCell::Text(_) => "TEXT",
        SqliteCell::Blob(_) => "BLOB",
    };
    crate::error::fail(format!(
        "mismatched types; Rust type `{expected}` is not compatible with SQLite type `{kind}`"
    ))
}
