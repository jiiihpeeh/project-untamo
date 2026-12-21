use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE timers ADD COLUMN Kind TEXT DEFAULT 'stopwatch'",
        "ALTER TABLE timers ADD COLUMN DurationMs INTEGER DEFAULT 0",
        "ALTER TABLE timers ADD COLUMN RemainingMs INTEGER DEFAULT 0",
        "ALTER TABLE timers ADD COLUMN Running INTEGER DEFAULT 0",
        "ALTER TABLE timers ADD COLUMN EndsAt INTEGER DEFAULT 0",
        "ALTER TABLE timers ADD COLUMN Updated INTEGER DEFAULT 0",
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}
