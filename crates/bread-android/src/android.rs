//! NativeActivity entry point and the frame loop.
//!
//! Flow: init logcat + panic hook → loop polling Android events → on
//! `InitWindow` bootstrap the renderer (all GPU work) → render frames at the
//! FIFO-present cadence → on `TerminateWindow` drop GPU state → on `Destroy`
//! return. GPU init failure is logged at FATAL with the reason, then we
//! return; the glue finishes the activity. A device with no usable Vulkan
//! path therefore fails loudly (logcat marker `BREAD-gpu FATAL`, no frames
//! presented) instead of showing a silent black screen.

use std::time::Duration;

use android_activity::input::InputEvent;
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};

use crate::gpu::AndroidRenderer;
use crate::logcat;

/// NativeActivity entry point (Rust ABI, per android-activity glue).
#[unsafe(no_mangle)]
pub extern "Rust" fn android_main(app: AndroidApp) {
    logcat::init_android_logging("info");
    logcat::install_panic_hook();
    tracing::info!(banner = %bread_core::version::build_banner(), "BREAD android activity starting");

    let mut renderer: Option<AndroidRenderer> = None;
    let mut gpu_failed = false;
    let mut destroy_requested = false;

    loop {
        // Drain pending events; the render path below throttles on FIFO
        // present. 16 ms keeps idle polling cheap while there is no window.
        app.poll_events(Some(Duration::ZERO), |event| match event {
            PollEvent::Main(MainEvent::InitWindow { .. }) => {
                tracing::info!("window created; bootstrapping renderer");
                match app.native_window() {
                    Some(window) => {
                        let (w, h) = (window.width(), window.height());
                        let assets = app.asset_manager();
                        match AndroidRenderer::new(window, &assets) {
                            Ok(r) => {
                                tracing::info!(width = w, height = h, "renderer online");
                                renderer = Some(r);
                            }
                            Err(e) => {
                                // Honest failure: FATAL marker + flag; we
                                // return below and the glue finishes the
                                // activity. No silent black screen.
                                logcat::write_fatal(
                                    "BREAD-gpu",
                                    &format!("renderer bootstrap failed: {e}"),
                                );
                                gpu_failed = true;
                            }
                        }
                    }
                    None => {
                        logcat::write_fatal("BREAD-gpu", "InitWindow delivered no window handle");
                        gpu_failed = true;
                    }
                }
            }
            PollEvent::Main(MainEvent::TerminateWindow { .. }) => {
                tracing::info!("window terminated; dropping renderer");
                renderer = None;
            }
            PollEvent::Main(MainEvent::WindowResized { .. }) => {
                if let (Some(r), Some(window)) = (renderer.as_mut(), app.native_window()) {
                    r.resize(window.width().max(0) as u32, window.height().max(0) as u32);
                }
            }
            PollEvent::Main(MainEvent::Resume { .. }) => {
                tracing::info!("activity resumed");
            }
            PollEvent::Main(MainEvent::Pause) => {
                tracing::info!("activity paused");
            }
            PollEvent::Main(MainEvent::GainedFocus) => {
                tracing::info!("activity gained focus");
            }
            PollEvent::Main(MainEvent::LostFocus) => {
                tracing::info!("activity lost focus");
            }
            PollEvent::Main(MainEvent::LowMemory) => {
                tracing::warn!("system low memory signal received (no action taken yet)");
            }
            PollEvent::Main(MainEvent::RedrawNeeded { .. }) => {
                // We render continuously; no special-casing needed.
            }
            PollEvent::Main(MainEvent::Destroy) => {
                tracing::info!("activity destroyed; exiting frame loop");
                destroy_requested = true;
            }
            PollEvent::Main(MainEvent::InputAvailable) => {
                // Phase 7a: route touch into the player controller. Key
                // events stay unhandled until gameplay bindings land.
                if let (Some(r), Ok(mut iter)) = (renderer.as_mut(), app.input_events_iter()) {
                    while iter.next(|event| match event {
                        InputEvent::MotionEvent(motion) => {
                            r.on_motion(&motion);
                            InputStatus::Handled
                        }
                        _ => InputStatus::Unhandled,
                    }) {}
                }
            }
            PollEvent::Wake | PollEvent::Timeout => {}
            _ => {
                tracing::debug!("unhandled android poll/event variant");
            }
        });

        if gpu_failed {
            // Give the FATAL logcat line a moment to flush, then finish.
            std::thread::sleep(Duration::from_millis(50));
            return;
        }
        if destroy_requested {
            return;
        }

        match renderer.as_mut() {
            Some(r) => {
                r.render();
            }
            None => {
                std::thread::sleep(Duration::from_millis(16));
            }
        }
    }
}
