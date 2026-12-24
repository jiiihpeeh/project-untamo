use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn edit_user_password_verification_is_rate_limited(app: Application) -> laravel::Result<()> {
    let email = "edit-rate@example.com";
    let password = "Correct-Horse-Battery-Staple-77!";
    app.post("/register")
        .json(json!({ "email": email, "password": password, "firstName": "E", "lastName": "U", "question": "" }))
        .await
        .assert_ok();
    let token = app
        .post("/login")
        .json(json!({ "email": email, "password": password }))
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let body = json!({
        "email": email,
        "firstName": "E",
        "lastName": "U",
        "screenName": "E U",
        "password": "wrong-password",
        "changePassword": ""
    });
    for _ in 0..10 {
        let response = app
            .put(format!("/api/edit-user/{email}"))
            .header("token", &token)
            .json(body.clone())
            .await;
        assert_eq!(response.status().as_u16(), 400);
    }
    app.put(format!("/api/edit-user/{email}"))
        .header("token", &token)
        .json(body)
        .await
        .assert_status(429);
    Ok(())
}
