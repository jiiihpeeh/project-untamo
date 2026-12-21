use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE timers ADD COLUMN Devices TEXT DEFAULT '[]'")
        .statement()
        .await?;
    Ok(())
}
