use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard};

use chrono::Local;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use untamo_core::PersistedState;
use untamo_core::models::{
    AdminUser, Alarm, AlarmCases, ColorMode, Device, DeviceType, OwnerConfig, SessionStatus, Timer,
    UserInfo,
};

use crate::app::UntamoApp;
use crate::ui::state::{AdminUi, AlarmEditorUi, OwnerTiming, OwnerUi, Route};

/// wgpu/llvmpipe snapshot rendering is not safe to drive concurrently from
/// multiple test threads in the same process; serialize harness runs.
static KITTEST_LOCK: Mutex<()> = Mutex::new(());

fn test_guard() -> MutexGuard<'static, ()> {
    KITTEST_LOCK.lock().unwrap_or_else(|err| err.into_inner())
}

fn base_state(theme: ColorMode) -> PersistedState {
    PersistedState {
        token: "test-token".to_owned(),
        user: UserInfo {
            user: "user-1".to_owned(),
            email: "demo@example.com".to_owned(),
            screen_name: "Demo User".to_owned(),
            first_name: "Demo".to_owned(),
            last_name: "User".to_owned(),
            admin: true,
            owner: true,
            active: true,
        },
        devices: vec![
            Device {
                id: "dev-desktop".to_owned(),
                device_name: "Desktop".to_owned(),
                device_type: DeviceType::Desktop,
            },
            Device {
                id: "dev-phone".to_owned(),
                device_name: "Phone".to_owned(),
                device_type: DeviceType::Phone,
            },
        ],
        viewable_devices: vec!["dev-desktop".to_owned(), "dev-phone".to_owned()],
        current_device: Some("dev-desktop".to_owned()),
        theme,
        is_light: matches!(theme, ColorMode::Light),
        nav_bar_top: true,
        height: 56,
        mt: 56,
        mb: 0,
        clock24: true,
        ..PersistedState::default()
    }
}

fn test_alarm(id: &str, label: &str, time: [u8; 2], date: [u16; 3]) -> Alarm {
    Alarm {
        id: id.to_owned(),
        occurrence: AlarmCases::Once,
        time,
        weekdays: 0,
        date,
        label: label.to_owned(),
        devices: vec!["dev-desktop".to_owned()],
        snooze: vec![0],
        tune: "rooster".to_owned(),
        active: true,
        modified: 1,
        fingerprint: String::new(),
        close_task: false,
        offline: false,
    }
}

fn with_alarms(mut state: PersistedState) -> PersistedState {
    state.alarms = vec![
        test_alarm("alarm-1", "Morning alarm", [7, 30], [2099, 1, 1]),
        test_alarm("alarm-2", "Evening alarm", [19, 10], [2099, 1, 2]),
    ];
    state
}

fn render_snapshot(
    state: PersistedState,
    setup: impl FnOnce(&mut UntamoApp) + 'static,
    size: egui::Vec2,
    name: &str,
) {
    let _guard = test_guard();
    let theme = match state.theme {
        ColorMode::Dark => egui::Theme::Dark,
        _ => egui::Theme::Light,
    };
    let state_slot = RefCell::new(Some(state));
    let mut app: Option<UntamoApp> = None;
    let mut setup = Some(setup);
    let mut harness = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(1.0)
        .with_theme(theme)
        .with_accessibility_check(true)
        .with_context_setup(|ctx| {
            crate::ui::theme::install_fonts(ctx);
            egui_extras::install_image_loaders(ctx);
        })
        .build_ui(move |ui| {
            if app.is_none() {
                let state = state_slot.borrow_mut().take().expect("state");
                let mut created = UntamoApp::new_for_test(ui.ctx(), state);
                if let Some(setup) = setup.take() {
                    setup(&mut created);
                }
                app = Some(created);
            }
            app.as_mut().expect("app").draw(ui);
        });
    harness.run();
    harness.snapshot(name);
}

fn build_harness(
    state: PersistedState,
    setup: impl FnOnce(&mut UntamoApp) + 'static,
    size: egui::Vec2,
) -> Harness<'static, ()> {
    let state_slot = RefCell::new(Some(state));
    let mut app: Option<UntamoApp> = None;
    let mut setup = Some(setup);
    let mut harness = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(1.0)
        .with_accessibility_check(true)
        .with_context_setup(|ctx| {
            crate::ui::theme::install_fonts(ctx);
            egui_extras::install_image_loaders(ctx);
        })
        .build_ui(move |ui| {
            if app.is_none() {
                let state = state_slot.borrow_mut().take().expect("state");
                let mut created = UntamoApp::new_for_test(ui.ctx(), state);
                if let Some(setup) = setup.take() {
                    setup(&mut created);
                }
                app = Some(created);
            }
            app.as_mut().expect("app").draw(ui);
        });
    harness.run();
    harness
}

fn build_harness_with_app_scaled(
    state: PersistedState,
    setup: impl FnOnce(&mut UntamoApp) + 'static,
    size: egui::Vec2,
    pixels_per_point: f32,
    zoom_factor: Option<f32>,
) -> (Harness<'static, ()>, Rc<RefCell<Option<UntamoApp>>>) {
    let state_slot = RefCell::new(Some(state));
    let app_slot: Rc<RefCell<Option<UntamoApp>>> = Rc::new(RefCell::new(None));
    let app_handle = app_slot.clone();
    let mut setup = Some(setup);
    let harness = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(pixels_per_point)
        .with_accessibility_check(true)
        .with_context_setup(move |ctx| {
            crate::ui::theme::install_fonts(ctx);
            egui_extras::install_image_loaders(ctx);
            if let Some(zoom_factor) = zoom_factor {
                ctx.set_zoom_factor(zoom_factor);
            }
        })
        .build_ui(move |ui| {
            let mut slot = app_handle.borrow_mut();
            if slot.is_none() {
                let state = state_slot.borrow_mut().take().expect("state");
                let mut created = UntamoApp::new_for_test(ui.ctx(), state);
                if let Some(setup) = setup.take() {
                    setup(&mut created);
                }
                *slot = Some(created);
            }
            slot.as_mut().expect("app").draw(ui);
        });
    (harness, app_slot)
}

fn build_harness_with_app(
    state: PersistedState,
    setup: impl FnOnce(&mut UntamoApp) + 'static,
    size: egui::Vec2,
) -> (Harness<'static, ()>, Rc<RefCell<Option<UntamoApp>>>) {
    build_harness_with_app_scaled(state, setup, size, 1.0, None)
}

#[test]
fn snapshot_login_light_desktop() {
    let state = PersistedState {
        theme: ColorMode::Light,
        is_light: true,
        ..PersistedState::default()
    };
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::NotValid;
            app.route = Route::Login;
        },
        egui::vec2(900.0, 700.0),
        "login_light_desktop",
    );
}

#[test]
fn snapshot_login_dark_mobile() {
    let state = PersistedState {
        theme: ColorMode::Dark,
        is_light: false,
        ..PersistedState::default()
    };
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::NotValid;
            app.route = Route::Login;
            app.login.email = "demo@example.com".to_owned();
            app.login.password = "correct-horse".to_owned();
        },
        egui::vec2(390.0, 844.0),
        "login_dark_mobile",
    );
}

#[test]
fn snapshot_alarm_list_light_desktop() {
    let state = with_alarms(base_state(ColorMode::Light));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
        },
        egui::vec2(900.0, 700.0),
        "alarm_list_light_desktop",
    );
}

#[test]
fn snapshot_alarm_list_dark_mobile() {
    let state = with_alarms(base_state(ColorMode::Dark));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
        },
        egui::vec2(390.0, 844.0),
        "alarm_list_dark_mobile",
    );
}

#[test]
fn snapshot_settings_light_desktop() {
    let state = with_alarms(base_state(ColorMode::Light));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.settings.show = true;
            app.settings.dialog_size = 1;
        },
        egui::vec2(900.0, 760.0),
        "settings_light_desktop",
    );
}

#[test]
fn snapshot_settings_dark_mobile() {
    let state = with_alarms(base_state(ColorMode::Dark));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.settings.show = true;
            app.settings.dialog_size = 1;
        },
        egui::vec2(390.0, 844.0),
        "settings_dark_mobile",
    );
}

#[test]
fn snapshot_device_options_dark_mobile() {
    let mut state = with_alarms(base_state(ColorMode::Dark));
    state.devices.push(Device {
        id: "dev-tablet".to_owned(),
        device_name: "Living Room Tablet".to_owned(),
        device_type: DeviceType::Tablet,
    });
    state.viewable_devices.push("dev-tablet".to_owned());
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.show_device_menu = true;
        },
        egui::vec2(390.0, 844.0),
        "device_options_dark_mobile",
    );
}

#[test]
fn snapshot_alarm_editor_light_desktop() {
    let state = with_alarms(base_state(ColorMode::Light));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            let mut draft = test_alarm("alarm-1", "Work", [8, 0], [0, 0, 0]);
            draft.occurrence = AlarmCases::Weekly;
            draft.weekdays = 0b0011111;
            app.alarm_editor = AlarmEditorUi::for_alarm(None, draft);
        },
        egui::vec2(900.0, 760.0),
        "alarm_editor_light_desktop",
    );
}

#[test]
fn snapshot_alarm_editor_dark_mobile() {
    let state = with_alarms(base_state(ColorMode::Dark));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            let mut draft = test_alarm("alarm-1", "Work", [8, 0], [0, 0, 0]);
            draft.occurrence = AlarmCases::Weekly;
            draft.weekdays = 0b0011111;
            app.alarm_editor = AlarmEditorUi::for_alarm(None, draft);
        },
        egui::vec2(390.0, 844.0),
        "alarm_editor_dark_mobile",
    );
}

#[test]
fn snapshot_welcome_light_mobile() {
    let state = base_state(ColorMode::Light);
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Welcome;
            app.state.current_device = None;
        },
        egui::vec2(390.0, 844.0),
        "welcome_light_mobile",
    );
}

#[test]
fn snapshot_play_alarm_dark_mobile() {
    let state = with_alarms(base_state(ColorMode::Dark));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::PlayAlarm;
            app.ringing_alarm = Some("alarm-1".to_owned());
        },
        egui::vec2(390.0, 844.0),
        "play_alarm_dark_mobile",
    );
}

#[test]
fn snapshot_user_menu_light_mobile() {
    let state = with_alarms(base_state(ColorMode::Light));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.user_menu.show = true;
        },
        egui::vec2(390.0, 844.0),
        "user_menu_light_mobile",
    );
}

#[test]
fn snapshot_profile_dark_mobile() {
    let state = with_alarms(base_state(ColorMode::Dark));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.profile.open = true;
            app.profile.screen_name = "Demo User".to_owned();
            app.profile.first_name = "Demo".to_owned();
            app.profile.last_name = "User".to_owned();
            app.profile.email = "demo@example.com".to_owned();
        },
        egui::vec2(390.0, 844.0),
        "profile_dark_mobile",
    );
}

#[test]
fn snapshot_alarm_colors_light_desktop() {
    let state = with_alarms(base_state(ColorMode::Light));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.colors.open = true;
            app.colors.colors = app.state.card_colors.clone();
            app.colors.target = 0;
        },
        egui::vec2(900.0, 760.0),
        "alarm_colors_light_desktop",
    );
}

#[test]
fn snapshot_about_light_desktop() {
    let state = with_alarms(base_state(ColorMode::Light));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.user_menu.show_about = true;
        },
        egui::vec2(900.0, 700.0),
        "about_light_desktop",
    );
}

#[test]
fn snapshot_register_dark_mobile() {
    let state = PersistedState {
        theme: ColorMode::Dark,
        is_light: false,
        ..PersistedState::default()
    };
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::NotValid;
            app.route = Route::Register;
            app.register.first_name = "Demo".to_owned();
            app.register.last_name = "User".to_owned();
            app.register.email = "demo@example.com".to_owned();
            app.register.password = "correct-horse".to_owned();
            app.register.confirm_password = "correct-horse".to_owned();
            app.register.form_pass = true;
            app.register.last_check_key =
                "correct-horse\u{1f}demo@example.com\u{1f}Demo\u{1f}User".to_owned();
        },
        egui::vec2(390.0, 844.0),
        "register_dark_mobile",
    );
}

#[test]
fn snapshot_activate_light_mobile() {
    let state = PersistedState {
        theme: ColorMode::Light,
        is_light: true,
        ..PersistedState::default()
    };
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Activate;
            app.route = Route::Activate;
            app.activate.captcha_loaded = true;
            app.activate.captcha = "1234".to_owned();
            app.activate.verification = "AB12-CD34".to_owned();
        },
        egui::vec2(390.0, 844.0),
        "activate_light_mobile",
    );
}

#[test]
fn snapshot_reset_password_dark_mobile() {
    let state = PersistedState {
        theme: ColorMode::Dark,
        is_light: false,
        ..PersistedState::default()
    };
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::NotValid;
            app.route = Route::ResetPassword;
            app.reset.email = "demo@example.com".to_owned();
            app.reset.password = "new-password".to_owned();
            app.reset.confirm_password = "new-password".to_owned();
            app.reset.token = "reset-token".to_owned();
        },
        egui::vec2(390.0, 844.0),
        "reset_password_dark_mobile",
    );
}

#[test]
fn snapshot_qr_login_light_mobile() {
    let state = base_state(ColorMode::Light);
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::NotValid;
            app.route = Route::Login;
            app.qr.login_open = true;
        },
        egui::vec2(390.0, 844.0),
        "qr_login_light_mobile",
    );
}

#[test]
fn snapshot_qr_pairing_dark_mobile() {
    let state = base_state(ColorMode::Dark);
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.qr.pair_open = true;
            app.qr.token = "pair-token".to_owned();
            app.qr.last_fetch_ms = Local::now().timestamp_millis();
        },
        egui::vec2(390.0, 844.0),
        "qr_pairing_dark_mobile",
    );
}

#[test]
fn snapshot_add_device_light_mobile() {
    let state = with_alarms(base_state(ColorMode::Light));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.add_device.open = true;
            app.add_device.name = "Bedroom Speaker".to_owned();
            app.add_device.device_type = DeviceType::IoT;
        },
        egui::vec2(390.0, 844.0),
        "add_device_light_mobile",
    );
}

#[test]
fn snapshot_delete_alarm_dark_mobile() {
    let state = with_alarms(base_state(ColorMode::Dark));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.delete_alarm.open = true;
            app.delete_alarm.id = Some("alarm-1".to_owned());
        },
        egui::vec2(390.0, 844.0),
        "delete_alarm_dark_mobile",
    );
}

#[test]
fn admin_page_renders_on_narrow_screen() {
    let _guard = test_guard();
    let mut state = base_state(ColorMode::Dark);
    state.theme = ColorMode::Dark;
    let harness = build_harness(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Admin;
            app.admin = AdminUi {
                time: i64::MAX / 2,
                token: "admin-token".to_owned(),
                users_loaded: true,
                users: vec![
                    AdminUser {
                        user: "user-1".to_owned(),
                        email: "demo@example.com".to_owned(),
                        active: true,
                        admin: true,
                        owner: true,
                    },
                    AdminUser {
                        user: "user-2".to_owned(),
                        email: "second@example.com".to_owned(),
                        active: true,
                        admin: false,
                        owner: false,
                    },
                ],
                ..AdminUi::default()
            };
        },
        egui::vec2(390.0, 844.0),
    );
    let _ = harness.get_by_label("Update User List");
    let _ = harness.get_by_label("Server Configuration (Owner Only)");
    assert!(harness.get_all_by_label("Active:").count() >= 2);
    let _ = harness.get_by_label("Email: demo@example.com");
}

#[test]
fn owner_page_renders_on_narrow_screen() {
    let _guard = test_guard();
    let state = base_state(ColorMode::Light);
    let harness = build_harness(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Owner;
            app.admin.time = i64::MAX / 2;
            app.owner = OwnerUi {
                config: Some(OwnerConfig {
                    owner_id: "owner-id".to_owned(),
                    email: "demo@example.com".to_owned(),
                    email_identity: "Demo".to_owned(),
                    password: String::new(),
                    email_port: 587,
                    email_server: "smtp.example.com".to_owned(),
                    email_plain_auth: false,
                    activate_auto: true,
                    activate_email: false,
                    session_length: 31_536_000_000,
                    database_path: "/tmp/untamo.sqlite".to_owned(),
                    database_type: "turso-local".to_owned(),
                    database_auth_configured: false,
                }),
                error: None,
                timing: OwnerTiming::from_ms(31_536_000_000),
                port_text: "587".to_owned(),
                show_owner_id: false,
                show_password_email: false,
            };
        },
        egui::vec2(390.0, 844.0),
    );
    let _ = harness.get_by_label("Server Configuration");
    let _ = harness.get_by_label("Turso (local)");
    let _ = harness.get_by_label("Session Length");
    let _ = harness.get_by_label("Apply");
    let _ = harness.get_by_label("Cancel");
}

#[test]
fn guest_login_enters_local_workspace() {
    let _guard = test_guard();
    let state = PersistedState {
        theme: ColorMode::Light,
        is_light: true,
        nav_bar_top: true,
        height: 56,
        mt: 56,
        ..PersistedState::default()
    };
    let (mut harness, app_slot) = build_harness_with_app(
        state,
        |app| {
            app.session = SessionStatus::NotValid;
            app.route = Route::Login;
        },
        egui::vec2(900.0, 700.0),
    );
    harness.run();
    harness.get_by_label("Continue without an account").click();
    harness.run();
    {
        let slot = app_slot.borrow();
        let app = slot.as_ref().expect("app");
        assert_eq!(app.session, SessionStatus::Guest);
        assert_eq!(app.route, Route::Alarms);
        assert!(app.state.guest);
        assert_eq!(app.state.devices.len(), 1);
        assert_eq!(app.state.devices[0].device_name, "This device");
        assert_eq!(
            app.state.current_device.as_deref(),
            Some(app.state.guest_device_id.as_str())
        );
    }
    let _ = harness.get_by_label("Timers");
    let _ = harness.get_by_label("Stopwatch");
    let _ = harness.get_by_label("Alarms");
    harness.get_by_label("Guest menu").click();
    harness.run();
    let _ = harness.get_by_label("Log In");
    harness.get_by_label("Log In").click();
    harness.run();
    let _ = harness.get_by_label("Continue to Log In");
    {
        let slot = app_slot.borrow();
        let app = slot.as_ref().expect("app");
        assert_eq!(app.session, SessionStatus::Guest);
        assert_eq!(app.route, Route::Alarms);
        assert!(app.state.guest);
    }
    harness.get_by_label("Cancel").click();
    harness.run();
}

#[test]
fn login_tab_order_follows_form_fields() {
    let _guard = test_guard();
    let state = PersistedState {
        theme: ColorMode::Light,
        is_light: true,
        ..PersistedState::default()
    };
    let (mut harness, _app_slot) = build_harness_with_app(
        state,
        |app| {
            app.session = SessionStatus::NotValid;
            app.route = Route::Login;
        },
        egui::vec2(900.0, 700.0),
    );
    harness.run();

    let order = [
        (egui::Role::Button, "Open settings"),
        (egui::Role::Button, "About"),
        (egui::Role::Button, "Server Location"),
        (egui::Role::Button, "Register"),
        (egui::Role::TextInput, "Email"),
        (egui::Role::PasswordInput, "Password"),
        (egui::Role::Button, "Continue without an account"),
        (egui::Role::Button, "Forgot Password?"),
        (egui::Role::Button, "Reset Password"),
        (egui::Role::Button, "Didn't receive an activation email?"),
        (egui::Role::Button, "Scan QR code"),
    ];
    for (index, (role, label)) in order.into_iter().enumerate() {
        harness.key_press(egui::Key::Tab);
        harness.run();
        assert!(
            harness.get_by_role_and_label(role, label).is_focused(),
            "tab stop {index} should be {label}"
        );
    }
    harness.key_press(egui::Key::Tab);
    harness.run();
    assert!(
        harness
            .get_by_role_and_label(egui::Role::Button, "Open settings")
            .is_focused(),
        "tab order should wrap back to the first control"
    );
}

#[test]
fn high_dpi_mobile_layout_keeps_controls_accessible() {
    let _guard = test_guard();
    let state = with_alarms(base_state(ColorMode::Dark));
    let (mut harness, _app_slot) = build_harness_with_app_scaled(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.settings.show = true;
        },
        egui::vec2(390.0, 844.0),
        2.0,
        None,
    );
    harness.run();
    let _ = harness.get_by_role_and_label(egui::Role::Slider, "Panel Size");
    let _ = harness.get_by_label("Set Alarm Colors");
    let _ = harness.get_by_role_and_label(egui::Role::ComboBox, "Close Task");
}

#[test]
fn large_ui_zoom_keeps_controls_accessible() {
    let _guard = test_guard();
    let state = with_alarms(base_state(ColorMode::Dark));
    let (mut harness, _app_slot) = build_harness_with_app_scaled(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.settings.show = true;
        },
        egui::vec2(390.0, 844.0),
        1.0,
        Some(1.5),
    );
    harness.run();
    let _ = harness.get_by_role_and_label(egui::Role::Slider, "Panel Size");
    let _ = harness.get_by_label("Set Alarm Colors");
    let _ = harness.get_by_role_and_label(egui::Role::ComboBox, "Notification");
}

#[test]
fn settings_modal_closes_on_escape() {
    let _guard = test_guard();
    let state = with_alarms(base_state(ColorMode::Light));
    let (mut harness, app_slot) = build_harness_with_app(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.settings.show = true;
        },
        egui::vec2(900.0, 760.0),
    );
    harness.run();
    assert!(app_slot.borrow().as_ref().unwrap().settings.show);

    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(!app_slot.borrow().as_ref().unwrap().settings.show);
}

#[test]
fn profile_checkbox_and_cancel_work_from_keyboard() {
    let _guard = test_guard();
    let state = base_state(ColorMode::Light);
    let (mut harness, app_slot) = build_harness_with_app(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.profile.open = true;
        },
        egui::vec2(900.0, 760.0),
    );
    harness.run();
    assert!(
        !app_slot
            .borrow()
            .as_ref()
            .unwrap()
            .profile
            .change_password_enabled
    );

    harness
        .get_by_role_and_label(egui::Role::CheckBox, "Change Password")
        .focus();
    harness.run();
    harness.key_press(egui::Key::Space);
    harness.run();
    assert!(
        app_slot
            .borrow()
            .as_ref()
            .unwrap()
            .profile
            .change_password_enabled
    );

    harness.get_by_label("Cancel").focus();
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(!app_slot.borrow().as_ref().unwrap().profile.open);
}

#[test]
fn settings_slider_works_from_keyboard() {
    let _guard = test_guard();
    let state = with_alarms(base_state(ColorMode::Light));
    let (mut harness, app_slot) = build_harness_with_app(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Alarms;
            app.settings.show = true;
        },
        egui::vec2(900.0, 760.0),
    );
    harness.run();
    assert_eq!(app_slot.borrow().as_ref().unwrap().state.height, 56);

    harness
        .get_by_role_and_label(egui::Role::Slider, "Panel Size")
        .focus();
    harness.run();
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    assert_eq!(app_slot.borrow().as_ref().unwrap().state.height, 57);

    harness
        .get_by_role_and_label(egui::Role::Slider, "Panel Size")
        .focus();
    harness.run();
    harness.key_press(egui::Key::ArrowLeft);
    harness.run();
    assert_eq!(app_slot.borrow().as_ref().unwrap().state.height, 56);
}

#[test]
fn alarm_pop_toggles_and_closes_on_outside_click() {
    let _guard = test_guard();
    let state = with_alarms(base_state(ColorMode::Dark));
    let state_slot = RefCell::new(Some(state));
    let app_slot: Rc<RefCell<Option<UntamoApp>>> = Rc::new(RefCell::new(None));
    let app_handle = app_slot.clone();
    let mut setup = Some(|app: &mut UntamoApp| {
        app.session = SessionStatus::Valid;
        app.route = Route::Alarms;
    });
    let mut harness = Harness::builder()
        .with_size(egui::vec2(900.0, 700.0))
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Dark)
        .with_accessibility_check(true)
        .with_context_setup(|ctx| {
            crate::ui::theme::install_fonts(ctx);
            egui_extras::install_image_loaders(ctx);
        })
        .build_ui(move |ui| {
            let mut slot = app_handle.borrow_mut();
            if slot.is_none() {
                let state = state_slot.borrow_mut().take().expect("state");
                let mut created = UntamoApp::new_for_test(ui.ctx(), state);
                if let Some(setup) = setup.take() {
                    setup(&mut created);
                }
                *slot = Some(created);
            }
            slot.as_mut().expect("app").draw(ui);
        });
    harness.run();
    assert!(!app_slot.borrow().as_ref().unwrap().alarm_pop);

    harness.get_by_label("Alarms").click();
    harness.run();
    assert!(app_slot.borrow().as_ref().unwrap().alarm_pop);
    let _ = harness.get_by_label("Add an Alarm");

    let outside = egui::pos2(20.0, 400.0);
    harness.hover_at(outside);
    harness.drag_at(outside);
    harness.run();
    assert!(!app_slot.borrow().as_ref().unwrap().alarm_pop);
    harness.drop_at(outside);
    harness.run();

    harness.get_by_label("Alarms").click();
    harness.run();
    assert!(app_slot.borrow().as_ref().unwrap().alarm_pop);
    harness.get_by_label("Alarms").click();
    harness.run();
    assert!(!app_slot.borrow().as_ref().unwrap().alarm_pop);
}

#[test]
fn snapshot_stopwatch_light_desktop() {
    let state = with_alarms(base_state(ColorMode::Light));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Stopwatch;
            app.stopwatch.elapsed_ms = 61_230;
            app.stopwatch.laps = vec![12_340, 61_230];
            app.stopwatch.title = "Morning Run".to_owned();
        },
        egui::vec2(900.0, 700.0),
        "stopwatch_light_desktop",
    );
}

#[test]
fn snapshot_timers_dark_mobile() {
    let state = with_alarms(base_state(ColorMode::Dark));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Timers;
            app.timer_editor.title = "Tea".to_owned();
            app.timer_editor.minutes = 5;
            let now = Local::now().timestamp_millis();
            let mut timer = Timer::new_countdown("Tea", 300_000, false, now);
            timer.remaining_ms = 120_000;
            timer.devices = vec!["dev-desktop".to_owned()];
            app.state.timers = vec![timer];
        },
        egui::vec2(390.0, 844.0),
        "timers_dark_mobile",
    );
}

#[test]
fn snapshot_timer_picker_dark_mobile() {
    let state = with_alarms(base_state(ColorMode::Dark));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Timers;
            app.timer_editor.title = "Tea".to_owned();
            app.timer_editor.hours = 5;
            app.timer_editor.minutes = 30;
            app.timer_editor.seconds = 15;
            app.open_timer_picker(0);
        },
        egui::vec2(390.0, 844.0),
        "timer_picker_dark_mobile",
    );
}

#[test]
fn snapshot_stopwatch_saved_light_desktop() {
    let mut state = with_alarms(base_state(ColorMode::Light));
    let mut timer = Timer::new_stopwatch("Morning Run", vec![12_340, 61_230], 1_735_000_000_000);
    timer.id = "stopwatch-saved".to_owned();
    state.timers = vec![timer];
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Stopwatch;
        },
        egui::vec2(900.0, 900.0),
        "stopwatch_saved_light_desktop",
    );
}

#[test]
fn snapshot_timer_finished_dark_mobile() {
    let state = with_alarms(base_state(ColorMode::Dark));
    render_snapshot(
        state,
        |app| {
            app.session = SessionStatus::Valid;
            app.route = Route::Timers;
            let now = Local::now().timestamp_millis();
            let mut timer = Timer::new_countdown("Tea", 300_000, false, now);
            timer.remaining_ms = 0;
            timer.devices = vec!["dev-desktop".to_owned()];
            app.state.timers = vec![timer.clone()];
            app.finished_timers = vec![timer];
        },
        egui::vec2(390.0, 844.0),
        "timer_finished_dark_mobile",
    );
}
