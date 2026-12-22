use lettre::message::{Mailbox, Message, header::ContentType};
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{SmtpTransport, Transport};

use crate::services::settings::Settings;

fn message_id() -> String {
    format!("<{}@untamo>", crate::support::token::generate_token(12))
}

pub async fn send_with_config(
    config: crate::services::settings::OwnerSettings,
    subject: &str,
    body: &str,
    recipient: &str,
) -> bool {
    if config.email.is_empty() || config.email_server.is_empty() || recipient.is_empty() {
        return false;
    }

    let from_address = config.email.clone();
    let from_name = if config.email_identity.is_empty() {
        None
    } else {
        Some(config.email_identity.clone())
    };
    let Ok(from) = from_address.parse() else {
        return false;
    };
    let Ok(to) = recipient.parse() else {
        return false;
    };
    let Ok(message) = Message::builder()
        .from(Mailbox::new(from_name, from))
        .to(Mailbox::new(None, to))
        .subject(subject)
        .message_id(Some(message_id()))
        .header(ContentType::TEXT_PLAIN)
        .body(body.to_owned())
    else {
        return false;
    };

    let server = config.email_server.clone();
    let port = config.email_port;
    let username = config.email.clone();
    let password = config.password.clone();
    let mechanism = if config.email_plain_auth {
        Mechanism::Plain
    } else {
        Mechanism::Login
    };

    tokio::task::spawn_blocking(move || {
        let builder = if port == 465 {
            match SmtpTransport::relay(&server) {
                Ok(builder) => builder.port(port),
                Err(error) => {
                    tracing::warn!(%error, "SMTP relay configuration failed; refusing plaintext fallback");
                    return false;
                }
            }
        } else {
            match SmtpTransport::starttls_relay(&server) {
                Ok(builder) => builder.port(port),
                Err(error) => {
                    tracing::warn!(%error, "SMTP STARTTLS configuration failed; refusing plaintext fallback");
                    return false;
                }
            }
        };

        let transport = builder
            .credentials(Credentials::new(username, password))
            .authentication(vec![mechanism])
            .build();

        transport.send(&message).is_ok()
    })
    .await
    .unwrap_or(false)
}

pub async fn send_email(settings: &Settings, subject: &str, body: &str, recipient: &str) -> bool {
    send_with_config(settings.snapshot(), subject, body, recipient).await
}

pub async fn send_email_background(settings: &Settings, subject: String, body: String, recipient: String) {
    let _ = send_email(settings, &subject, &body, &recipient).await;
}
