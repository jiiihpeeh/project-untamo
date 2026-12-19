use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS users (ID TEXT PRIMARY KEY, Email TEXT, FirstName TEXT, LastName TEXT, ScreenName TEXT, Admin INTEGER, Owner INTEGER, Active INTEGER, Password TEXT, Activate TEXT, Registered INTEGER, PasswordResetRequestTime INTEGER, PasswordResetToken TEXT)",
    )
    .statement()
    .await?;
    tx.query("CREATE UNIQUE INDEX IF NOT EXISTS users_email_index ON users (Email)")
        .statement()
        .await?;

    tx.query(
        "CREATE TABLE IF NOT EXISTS sessions (ID TEXT PRIMARY KEY, UserId TEXT, Token TEXT, WsToken TEXT, Time INTEGER, WsPair TEXT)",
    )
    .statement()
    .await?;
    tx.query("CREATE UNIQUE INDEX IF NOT EXISTS sessions_token_index ON sessions (Token)")
        .statement()
        .await?;
    tx.query("CREATE UNIQUE INDEX IF NOT EXISTS sessions_ws_token_index ON sessions (WsToken)")
        .statement()
        .await?;

    tx.query(
        "CREATE TABLE IF NOT EXISTS alarms (ID TEXT PRIMARY KEY, Occurrence TEXT, Time TEXT, Weekdays TEXT, Date TEXT, Label TEXT, Devices TEXT, Snooze TEXT, Tune TEXT, Active INTEGER, User TEXT, Modified INTEGER, Fingerprint TEXT, CloseTask INTEGER, Offline INTEGER)",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX IF NOT EXISTS alarms_user_index ON alarms (User)")
        .statement()
        .await?;

    tx.query(
        "CREATE TABLE IF NOT EXISTS devices (ID TEXT PRIMARY KEY, DeviceName TEXT, DeviceType TEXT, User TEXT)",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX IF NOT EXISTS devices_user_index ON devices (User)")
        .statement()
        .await?;

    tx.query(
        "CREATE TABLE IF NOT EXISTS admin (ID INTEGER PRIMARY KEY AUTOINCREMENT, Token TEXT, UserId TEXT, Time INTEGER)",
    )
    .statement()
    .await?;

    tx.query("CREATE TABLE IF NOT EXISTS qr (ID INTEGER PRIMARY KEY AUTOINCREMENT, Token TEXT, User TEXT, Time INTEGER)")
        .statement()
        .await?;
    tx.query("CREATE UNIQUE INDEX IF NOT EXISTS qr_token_index ON qr (Token)")
        .statement()
        .await?;

    tx.query(
        "CREATE TABLE IF NOT EXISTS webColors (ID INTEGER PRIMARY KEY AUTOINCREMENT, USER TEXT UNIQUE, WebColors TEXT)",
    )
    .statement()
    .await?;
    tx.query("CREATE UNIQUE INDEX IF NOT EXISTS web_colors_user_index ON webColors (USER)")
        .statement()
        .await?;

    tx.query(
        "CREATE TABLE IF NOT EXISTS timers (ID TEXT PRIMARY KEY, Title TEXT, Laps TEXT, User TEXT, Created INTEGER)",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX IF NOT EXISTS timers_user_index ON timers (User)")
        .statement()
        .await?;

    Ok(())
}
