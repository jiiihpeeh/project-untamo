use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Older databases could contain duplicate owners/admins created by
    // concurrent registration/admin-login requests. Keep the earliest owner
    // and the latest admin session per user before enforcing uniqueness.
    tx.query(
        "UPDATE users SET Owner = 0, Admin = 0 WHERE Owner = 1 AND ID NOT IN (SELECT ID FROM users WHERE Owner = 1 ORDER BY Registered ASC, ID ASC LIMIT 1)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE UNIQUE INDEX IF NOT EXISTS users_single_owner_index ON users (Owner) WHERE Owner = 1",
    )
    .statement()
    .await?;

    tx.query("DELETE FROM admin WHERE ID NOT IN (SELECT MAX(ID) FROM admin GROUP BY UserId)")
        .statement()
        .await?;
    tx.query("CREATE UNIQUE INDEX IF NOT EXISTS admin_user_index ON admin (UserId)")
        .statement()
        .await?;

    Ok(())
}
