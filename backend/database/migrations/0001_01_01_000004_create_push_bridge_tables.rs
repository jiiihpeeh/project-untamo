use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS push_bridge_users (UAID TEXT PRIMARY KEY, AppID TEXT NOT NULL, FCMToken TEXT NOT NULL, SecretHash TEXT NOT NULL, CreatedAt INTEGER NOT NULL, LastSeenAt INTEGER NOT NULL)",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX IF NOT EXISTS push_bridge_users_app_index ON push_bridge_users (AppID)")
        .statement()
        .await?;

    tx.query(
        "CREATE TABLE IF NOT EXISTS push_bridge_channels (ChannelID TEXT PRIMARY KEY, UAID TEXT NOT NULL, EndpointToken TEXT NOT NULL, CreatedAt INTEGER NOT NULL)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE UNIQUE INDEX IF NOT EXISTS push_bridge_channels_endpoint_index ON push_bridge_channels (EndpointToken)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX IF NOT EXISTS push_bridge_channels_uaid_index ON push_bridge_channels (UAID)",
    )
    .statement()
    .await?;

    Ok(())
}
