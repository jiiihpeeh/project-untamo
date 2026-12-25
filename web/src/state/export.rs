use js_sys::Uint8Array;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::window;

fn download_bytes(filename: &str, content_type: &str, bytes: &[u8]) {
    let Some(window) = window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let parts = js_sys::Array::new();
    let data = Uint8Array::from(bytes);
    parts.push(&JsValue::from(data));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(content_type);
    let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options) else {
        return;
    };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else {
        return;
    };
    if let Ok(element) = document.create_element("a")
        && let Ok(anchor) = element.dyn_into::<web_sys::HtmlAnchorElement>()
    {
        anchor.set_href(&url);
        anchor.set_download(filename);
        if let Some(body) = document.body() {
            let _ = body.append_child(&anchor);
        }
        anchor.click();
        anchor.remove();
    }
    let _ = web_sys::Url::revoke_object_url(&url);
}

pub(super) enum SaveTarget {
    Picker(JsValue),
    Fallback,
}

pub(super) async fn open_save_target(
    filename: &str,
    content_type: &str,
) -> Result<Option<SaveTarget>, String> {
    let picker = js_sys::Function::new_with_args(
        "filename, mime",
        r#"return (async () => {
            if (typeof window.showSaveFilePicker !== 'function') return 'fallback';
            try {
                const dot = filename.lastIndexOf('.');
                const ext = dot >= 0 ? filename.slice(dot) : '';
                const options = { suggestedName: filename };
                if (ext) {
                    options.types = [{ description: 'Export', accept: { [mime]: [ext] } }];
                }
                return await window.showSaveFilePicker(options);
            } catch (err) {
                if (err && err.name === 'AbortError') return 'cancelled';
                return 'fallback';
            }
        })()"#,
    );
    let value = picker
        .call2(
            &JsValue::UNDEFINED,
            &JsValue::from_str(filename),
            &JsValue::from_str(content_type),
        )
        .map_err(|err| crate::api::js_error(&err))?;
    let promise: js_sys::Promise = value
        .dyn_into()
        .map_err(|_| "Save dialog did not return a promise".to_owned())?;
    let result = JsFuture::from(promise)
        .await
        .map_err(|err| crate::api::js_error(&err))?;
    if let Some(text) = result.as_string() {
        match text.as_str() {
            "cancelled" => return Ok(None),
            "fallback" => return Ok(Some(SaveTarget::Fallback)),
            _ => {}
        }
    }
    Ok(Some(SaveTarget::Picker(result)))
}

pub(super) async fn write_save_target(
    target: SaveTarget,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
) -> Result<(), String> {
    match target {
        SaveTarget::Fallback => {
            download_bytes(filename, content_type, bytes);
            Ok(())
        }
        SaveTarget::Picker(handle) => {
            let writer = js_sys::Function::new_with_args(
                "handle, bytes, mime",
                r#"return (async () => {
                    const writable = await handle.createWritable();
                    await writable.write(new Blob([bytes], { type: mime }));
                    await writable.close();
                })()"#,
            );
            let data = Uint8Array::from(bytes);
            let value = writer
                .call3(
                    &JsValue::UNDEFINED,
                    &handle,
                    &JsValue::from(data),
                    &JsValue::from_str(content_type),
                )
                .map_err(|err| crate::api::js_error(&err))?;
            let promise: js_sys::Promise = value
                .dyn_into()
                .map_err(|_| "Save writer did not return a promise".to_owned())?;
            JsFuture::from(promise)
                .await
                .map_err(|err| crate::api::js_error(&err))?;
            Ok(())
        }
    }
}
