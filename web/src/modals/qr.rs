use std::cell::RefCell;

use base64::Engine as _;
use gloo_timers::callback::Interval;
use gloo_timers::future::TimeoutFuture;
use js_sys::{Array, Function, Reflect};
use leptos::prelude::*;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{HtmlVideoElement, MediaStream, MediaStreamConstraints, MediaStreamTrack, window};

use crate::icons::{Icon, LucideIcon};
use crate::state::{Store, ToastKind};
use crate::ui::input_value;
use untamo_core::models::{QR_LOGIN_PAYLOAD_PREFIX, QrLoginPayload};

thread_local! {
    static QR_STREAM: RefCell<Option<MediaStream>> = const { RefCell::new(None) };
    static QR_INTERVAL: RefCell<Option<Interval>> = const { RefCell::new(None) };
}

fn stop_qr_stream() {
    QR_STREAM.with(|slot| {
        if let Some(stream) = slot.borrow_mut().take() {
            let tracks = stream.get_tracks();
            for index in 0..tracks.length() {
                if let Ok(track) = tracks.get(index).dyn_into::<MediaStreamTrack>() {
                    track.stop();
                }
            }
        }
    });
}

fn parse_qr_payload(raw: &str, default_server: String) -> (String, String) {
    let trimmed = raw.trim();
    if let Some(payload) = QrLoginPayload::decode(trimmed) {
        let server = if payload.server.trim().is_empty() {
            default_server
        } else {
            payload.server.trim().trim_end_matches('/').to_owned()
        };
        return (server, payload.token);
    }
    if trimmed.starts_with(QR_LOGIN_PAYLOAD_PREFIX) {
        if trimmed
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
        {
            return (default_server, trimmed.to_owned());
        }
        return (String::new(), String::new());
    }
    let legacy = trimmed
        .strip_prefix('j')
        .filter(|rest| rest.starts_with('{'))
        .unwrap_or(trimmed);
    if legacy.starts_with('{') {
        let Ok(value) = js_sys::JSON::parse(legacy) else {
            return (String::new(), String::new());
        };
        (
            json_string_field(&value, "server"),
            json_string_field(&value, "token"),
        )
    } else {
        (default_server, trimmed.to_owned())
    }
}

fn json_string_field(value: &JsValue, key: &str) -> String {
    Reflect::get(value, &JsValue::from_str(key))
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_default()
}

const QR_LOGO_PNG: &[u8] = include_bytes!("../../assets/icon-128.png");

fn render_qr_data_url(payload: &str) -> Option<String> {
    let code =
        qrcode::QrCode::with_error_correction_level(payload.as_bytes(), qrcode::EcLevel::Q).ok()?;
    let width = code.width();
    let colors = code.to_colors();
    let mut path = String::new();
    for (index, color) in colors.iter().enumerate() {
        if *color == qrcode::Color::Dark {
            let x = index % width;
            let y = index / width;
            path.push_str(&format!("M{x} {y}h1v1h-1z"));
        }
    }
    let margin = 2;
    let size = width + margin * 2;
    let size_f = size as f64;
    let logo_side = size_f * 0.17;
    let logo_pad = size_f * 0.03;
    let box_side = logo_side + logo_pad * 2.0;
    let box_pos = (size_f - box_side) / 2.0;
    let logo_pos = box_pos + logo_pad;
    let logo_radius = (logo_pad * 1.5).max(0.6);
    let logo_data = base64::engine::general_purpose::STANDARD.encode(QR_LOGO_PNG);
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {size} {size}\" shape-rendering=\"crispEdges\"><rect width=\"{size}\" height=\"{size}\" fill=\"#ffffff\"/><path transform=\"translate({margin} {margin})\" d=\"{path}\" fill=\"#000000\"/><rect x=\"{box_pos:.2}\" y=\"{box_pos:.2}\" width=\"{box_side:.2}\" height=\"{box_side:.2}\" rx=\"{logo_radius:.2}\" fill=\"#ffffff\"/><image x=\"{logo_pos:.2}\" y=\"{logo_pos:.2}\" width=\"{logo_side:.2}\" height=\"{logo_side:.2}\" preserveAspectRatio=\"xMidYMid meet\" href=\"data:image/png;base64,{logo_data}\"/></svg>"
    );
    Some(format!(
        "data:image/svg+xml;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(svg)
    ))
}

fn qr_camera_unsupported_message() -> &'static str {
    if cfg!(debug_assertions) {
        "This browser cannot scan QR codes. Enter the payload below."
    } else {
        "This browser cannot scan QR codes. Use a supported browser or sign in with email and password."
    }
}

#[component]
pub(super) fn QrLoginModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let payload = RwSignal::new(String::new());
    let camera_error = RwSignal::new(String::new());
    let scanning = RwSignal::new(false);

    let submit_qr = Callback::new(move |raw: String| {
        let default_server = store.data.with_untracked(|data| data.state.address.clone());
        let (server, token) = parse_qr_payload(&raw, default_server);
        if token.is_empty() {
            store.toast(ToastKind::Error, "QR Login", "Invalid QR code payload");
            return;
        }
        scanning.set(false);
        stop_qr_stream();
        store.close_modal();
        store.login_with_qr(server, token);
    });

    let close = move || {
        scanning.set(false);
        stop_qr_stream();
        store.close_modal();
    };
    on_cleanup(move || {
        scanning.set(false);
        stop_qr_stream();
    });

    let start_scan = move || {
        stop_qr_stream();
        scanning.set(true);
        camera_error.set(String::new());
        spawn_local(async move {
            let Some(win) = window() else {
                camera_error.set("Camera is not available.".to_owned());
                scanning.set(false);
                return;
            };
            let media_devices = match win.navigator().media_devices() {
                Ok(devices) => devices,
                Err(_) => {
                    camera_error.set("Camera is not available.".to_owned());
                    scanning.set(false);
                    return;
                }
            };
            let window_js: JsValue = win.clone().into();
            let detector = Reflect::get(&window_js, &JsValue::from_str("BarcodeDetector"))
                .ok()
                .and_then(|value| value.dyn_into::<Function>().ok())
                .and_then(|constructor| {
                    let options = js_sys::Object::new();
                    let formats = Array::of1(&JsValue::from_str("qr_code"));
                    let _ = Reflect::set(
                        options.as_ref(),
                        &JsValue::from_str("formats"),
                        formats.as_ref(),
                    );
                    Reflect::construct(&constructor, &Array::of1(options.as_ref())).ok()
                });
            let Some(detector) = detector else {
                camera_error.set(qr_camera_unsupported_message().to_owned());
                scanning.set(false);
                return;
            };
            let detect_fn = Reflect::get(&detector, &JsValue::from_str("detect"))
                .ok()
                .and_then(|value| value.dyn_into::<Function>().ok());
            let Some(detect_fn) = detect_fn else {
                camera_error.set(qr_camera_unsupported_message().to_owned());
                scanning.set(false);
                return;
            };
            let constraints = MediaStreamConstraints::new();
            constraints.set_video_bool(true);
            constraints.set_audio_bool(false);
            let promise = match media_devices.get_user_media_with_constraints(&constraints) {
                Ok(promise) => promise,
                Err(_) => {
                    camera_error.set("Camera is not available.".to_owned());
                    scanning.set(false);
                    return;
                }
            };
            let stream_js = match JsFuture::from(promise).await {
                Ok(value) => value,
                Err(_) => {
                    camera_error.set("Camera permission denied or unavailable.".to_owned());
                    scanning.set(false);
                    return;
                }
            };
            let stream: MediaStream = match stream_js.dyn_into() {
                Ok(stream) => stream,
                Err(_) => {
                    camera_error.set("Camera is not available.".to_owned());
                    scanning.set(false);
                    return;
                }
            };
            QR_STREAM.with(|slot| *slot.borrow_mut() = Some(stream.clone()));
            let video = window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("qrScanReader"))
                .and_then(|element| element.dyn_into::<HtmlVideoElement>().ok());
            let Some(video) = video else {
                camera_error.set("Camera preview is unavailable.".to_owned());
                scanning.set(false);
                stop_qr_stream();
                return;
            };
            video.set_src_object(Some(&stream));
            let _ = video.play();

            while scanning.get_untracked() {
                let Some(video) = window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id("qrScanReader"))
                    .and_then(|element| element.dyn_into::<HtmlVideoElement>().ok())
                else {
                    break;
                };
                let Ok(result) = detect_fn.call1(&detector, video.as_ref()) else {
                    camera_error.set("QR scanning failed.".to_owned());
                    break;
                };
                let Ok(promise) = result.dyn_into::<js_sys::Promise>() else {
                    camera_error.set("QR scanning failed.".to_owned());
                    break;
                };
                if let Ok(value) = JsFuture::from(promise).await
                    && let Ok(array) = value.dyn_into::<Array>()
                    && array.length() > 0
                {
                    let first = array.get(0);
                    if let Ok(raw) = Reflect::get(&first, &JsValue::from_str("rawValue"))
                        && let Some(raw) = raw.as_string()
                    {
                        scanning.set(false);
                        stop_qr_stream();
                        submit_qr.run(raw);
                        break;
                    }
                }
                TimeoutFuture::new(250).await;
            }
            scanning.set(false);
            stop_qr_stream();
        });
    };

    modal_shell!(
        z = "1000",
        box_class = "modal-box max-w-sm",
        close = close,
        {
            <h3 class="font-bold text-lg mb-4">"Scan QR code"</h3>
            <div class="py-2">
                <video id="qrScanReader" class="w-full" autoplay=true playsinline=true></video>
            </div>
            {move || {
                let error = camera_error.get();
                if error.is_empty() {
                    None
                } else {
                    Some(view! { <p class="text-sm text-warning mb-2">{error}</p> })
                }
            }}
            <div class="modal-action">
                <button class="btn btn-primary" disabled=move || scanning.get() on:click=move |_| start_scan()>
                    {move || if scanning.get() { "Camera Active" } else { "Activate Camera" }}
                </button>
            </div>
            {move || {
                if cfg!(debug_assertions) {
                    Some(view! {
                        <>
                        <div class="divider my-2"></div>
                        <p class="text-sm opacity-70 mb-1">"Or enter the QR token / payload manually:"</p>
                        <input class="input input-bordered w-full" type="text"
                            prop:value=move || payload.get()
                            on:input=move |ev| payload.set(input_value(&ev)) />
                        </>
                    })
                } else {
                    None
                }
            }}
            <div class="modal-action">
                <button class="btn btn-outline btn-sm" on:click=move |_| close()>"Cancel"</button>
                {move || {
                    if cfg!(debug_assertions) {
                        Some(view! {
                            <button class="btn btn-success btn-sm" on:click=move |_| submit_qr.run(payload.get())>"Log In"</button>
                        })
                    } else {
                        None
                    }
                }}
            </div>
        }
    )
}

#[component]
pub(super) fn QrPairingModal() -> impl IntoView {
    let store = expect_context::<Store>();
    let payload = RwSignal::new(String::new());
    let qr_image = RwSignal::new(String::new());
    let close = move || store.close_modal();

    let refresh = Callback::new(move |_: ()| {
        let client = store.client();
        spawn_local(async move {
            if let Ok(response) = client.qr_token().await {
                let configured = store.data.with_untracked(|data| data.state.address.clone());
                let base = if response.server.trim().is_empty() {
                    configured
                } else {
                    response.server.trim().trim_end_matches('/').to_owned()
                };
                let value = QrLoginPayload {
                    token: response.qr_token,
                    server: base,
                }
                .encode()
                .unwrap_or_default();
                if let Some(image) = render_qr_data_url(&value) {
                    qr_image.set(image);
                }
                payload.set(value);
            }
        });
    });

    Effect::new(move |_| {
        refresh.run(());
        QR_INTERVAL.with(|slot| {
            if let Some(interval) = slot.borrow_mut().take() {
                interval.cancel();
            }
            *slot.borrow_mut() = Some(Interval::new(15_000, move || {
                refresh.run(());
            }));
        });
    });
    on_cleanup(move || {
        QR_INTERVAL.with(|slot| {
            if let Some(interval) = slot.borrow_mut().take() {
                interval.cancel();
            }
        });
    });

    modal_shell!(
        z = "1010",
        box_class = "modal-box max-w-sm",
        close = close,
        {
            <h3 class="font-bold text-lg mb-4">"Scan QR code"</h3>
            <div class="flex justify-center pb-4">
                {move || {
                    let image = qr_image.get();
                    if image.is_empty() {
                        None
                    } else {
                        Some(view! {
                            <img src=image alt="Pairing QR code" width="228" height="228"
                                style="background: white; border-radius: 6px;" />
                        })
                    }
                }}
            </div>
            <p class="text-sm opacity-70 mb-2">"Scan or copy this pairing payload:"</p>
            <textarea class="textarea textarea-bordered w-full" readonly rows="4"
                prop:value=move || payload.get()></textarea>
            <div class="modal-action">
                <button class="btn btn-sm" on:click=move |_| refresh.run(())>
                    <LucideIcon icon=Icon::RefreshCw size=14 />
                    "Refresh"
                </button>
            </div>
        }
    )
}
