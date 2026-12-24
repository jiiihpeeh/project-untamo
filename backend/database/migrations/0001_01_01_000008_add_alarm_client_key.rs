use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE alarms ADD COLUMN ClientKey TEXT")
        .statement()
        .await?;
    tx.query(
        "CREATE UNIQUE INDEX IF NOT EXISTS alarms_user_client_key_index ON alarms (User, ClientKey) WHERE ClientKey IS NOT NULL",
    )
    .statement()
    .await?;
    Ok(())
}
