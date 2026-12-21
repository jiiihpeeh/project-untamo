use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS push_subscriptions (ID INTEGER PRIMARY KEY AUTOINCREMENT, UserID TEXT NOT NULL, SessionID TEXT NOT NULL, Provider TEXT NOT NULL, Transport TEXT NOT NULL, Endpoint TEXT NOT NULL, UAID TEXT NOT NULL, ChannelID TEXT NOT NULL, CreatedAt INTEGER NOT NULL, LastSuccessAt INTEGER NOT NULL, FailureCount INTEGER NOT NULL)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE UNIQUE INDEX IF NOT EXISTS push_subscriptions_session_provider_transport_index ON push_subscriptions (SessionID, Provider, Transport)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX IF NOT EXISTS push_subscriptions_user_index ON push_subscriptions (UserID)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX IF NOT EXISTS push_subscriptions_session_index ON push_subscriptions (SessionID)",
    )
    .statement()
    .await?;

    Ok(())
}
