use super::UntamoApp;
#[allow(unsafe_code)]
pub fn run_android(app: winit::platform::android::activity::AndroidApp) {
    use std::sync::OnceLock;
    use tracing_subscriber::prelude::*;

    static LOGGING: OnceLock<()> = OnceLock::new();
    LOGGING.get_or_init(|| {
        let filter = tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,wgpu_hal=warn"));
        let android_layer = paranoid_android::layer(env!("CARGO_PKG_NAME"))
            .with_ansi(false)
            .with_thread_names(true);
        tracing_subscriber::registry()
            .with(filter)
            .with(android_layer)
            .init();
    });

    let previous_panic_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| "unknown".to_owned());
        tracing::error!(location = %location, "untamo panicked: {info}");
        previous_panic_hook(info);
    }));

    // SAFETY: android_main runs before eframe/wgpu spawn threads for this
    // process and this is the only place that sets these process env vars.
    unsafe {
        std::env::set_var("RUST_BACKTRACE", "full");
        // Android emulators (and some vendor Vulkan drivers) report
        // conformance version 0 even though they work for egui; wgpu hides
        // those adapters unless explicitly allowed.
        std::env::set_var("WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER", "1");
        if std::env::var_os("UNTAMO_EGUI_STATE").is_none()
            && let Some(dir) = app.internal_data_path()
        {
            let path = dir.join("untamo-egui").join("state.json");
            std::env::set_var("UNTAMO_EGUI_STATE", path);
        }
    }

    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
    use eframe::wgpu;
    let wgpu_backends = {
        let base = WgpuSetupCreateNew::without_display_handle();
        let probe = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            flags: wgpu::InstanceFlags::from_build_config().with_env(),
            ..base.instance_descriptor
        });
        let adapters = tokio::runtime::Builder::new_current_thread()
            .build()
            .map(|runtime| runtime.block_on(probe.enumerate_adapters(wgpu::Backends::VULKAN)))
            .unwrap_or_default();
        if adapters
            .iter()
            .any(|adapter| adapter.limits().max_buffer_size > 0)
        {
            wgpu::Backends::VULKAN
        } else {
            // Some Android emulator/vendor Vulkan drivers report unusable
            // adapter limits (for example max_buffer_size = 0). Fall back to
            // wgpu's GLES backend rather than leaving the app unable to start.
            wgpu::Backends::GL
        }
    };
    tracing::info!(?wgpu_backends, "Untamo Android startup");
    let mut wgpu_setup = WgpuSetupCreateNew::without_display_handle();
    wgpu_setup.instance_descriptor.backends = wgpu_backends;
    wgpu_setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, surface| {
        adapters
            .iter()
            .filter(|adapter| adapter.limits().max_buffer_size > 0)
            .filter(|adapter| {
                surface.is_none_or(|surface| !surface.get_capabilities(adapter).formats.is_empty())
            })
            .max_by_key(|adapter| {
                (
                    adapter.get_info().backend == wgpu::Backend::Vulkan,
                    adapter.limits().max_buffer_size,
                )
            })
            .cloned()
            .ok_or_else(|| {
                format!(
                    "no usable wgpu adapter found ({} enumerated)",
                    adapters.len()
                )
            })
    }));
    wgpu_setup.device_descriptor = std::sync::Arc::new(|adapter| {
        let supported = adapter.limits();
        let base = if adapter.get_info().backend == wgpu::Backend::Gl {
            wgpu::Limits::downlevel_webgl2_defaults()
        } else {
            wgpu::Limits::default()
        };
        let required_limits = wgpu::Limits {
            max_texture_dimension_2d: 8192,
            ..base
        }
        .or_worse_values_from(&supported);
        wgpu::DeviceDescriptor {
            label: Some("egui wgpu device"),
            required_limits,
            ..Default::default()
        }
    });
    let wgpu_options = WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(wgpu_setup),
        ..Default::default()
    };
    let platform_app = app.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Untamo"),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        android_app: Some(app),
        ..Default::default()
    };
    if let Err(err) = eframe::run_native(
        "Untamo",
        options,
        Box::new(move |cc| {
            crate::platform::init_android(platform_app, cc.egui_ctx.clone());
            Ok(Box::new(UntamoApp::new(cc)))
        }),
    ) {
        tracing::error!("Android eframe run failed: {err}");
    }
}
