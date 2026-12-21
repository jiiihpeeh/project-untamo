use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // The Go backend's SQLite schema for this table never matched the queries it ran, so the
    // outbound mail queue starts clean on migrated databases.
    tx.query("DROP INDEX IF EXISTS email").statement().await?;
    tx.query("DROP TABLE IF EXISTS email").statement().await?;
    tx.query(
        "CREATE TABLE IF NOT EXISTS email (ID INTEGER PRIMARY KEY AUTOINCREMENT, User TEXT, Success INTEGER, Subject TEXT, Body TEXT, Time INTEGER)",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX IF NOT EXISTS email_user_index ON email (User)")
        .statement()
        .await?;

    Ok(())
}
