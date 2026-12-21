use laravel::hash::PasswordHash;
use laravel::model::model;
use serde::{Deserialize, Serialize};

#[model(table = "users")]
pub struct User {
    #[key]
    #[column("ID")]
    pub id: String,
    #[column("Email")]
    pub email: String,
    #[column("FirstName")]
    pub first_name: String,
    #[column("LastName")]
    pub last_name: String,
    #[column("ScreenName")]
    pub screen_name: String,
    #[column("Admin")]
    pub admin: bool,
    #[column("Owner")]
    pub owner: bool,
    #[column("Active")]
    pub active: bool,
    #[column("Password")]
    #[serde(skip)]
    pub password: PasswordHash,
    #[column("Activate")]
    pub activate: String,
    #[column("Registered")]
    pub registered: i64,
    #[column("PasswordResetRequestTime")]
    pub password_reset_request_time: i64,
    #[column("PasswordResetToken")]
    pub password_reset_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserOut {
    pub user: String,
    pub email: String,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub last_name: String,
    pub screen_name: String,
    pub active: bool,
    pub admin: bool,
    pub owner: bool,
    #[serde(default)]
    pub registered: i64,
}

impl User {
    pub fn to_out(&self) -> UserOut {
        UserOut {
            user: self.id.clone(),
            email: self.email.clone(),
            first_name: self.first_name.clone(),
            last_name: self.last_name.clone(),
            screen_name: self.screen_name.clone(),
            active: self.active,
            admin: self.admin,
            owner: self.owner,
            registered: self.registered,
        }
    }

    pub fn screen_name_for(email: &str, first_name: &str, last_name: &str) -> String {
        if first_name.is_empty() && last_name.is_empty() {
            email.split('@').next().unwrap_or_default().to_owned()
        } else {
            format!("{first_name} {last_name}")
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EditUser {
    pub email: String,
    #[serde(rename = "firstName")]
    pub first_name: String,
    #[serde(rename = "lastName")]
    pub last_name: String,
    #[serde(rename = "screenName")]
    pub screen_name: String,
    pub password: String,
    #[serde(rename = "changePassword")]
    pub change_password: String,
}
