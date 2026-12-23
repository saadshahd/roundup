#![allow(clippy::disallowed_methods)]
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use native::gpu_surface::{InputSink, SurfaceInputEvent, SurfaceMetrics};
use tauri::{Manager, Runtime, WebviewWindow};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::Unpoisoned;

use super::input::dispatch_surface_input;
use super::state::{GpuTerminalState, is_wry_runtime};

pub(super) enum NativeEvent {
    Input(SurfaceInputEvent),
    WindowResync {
        metrics: SurfaceMetrics,
        reconfigure_engine: bool,
    },
}

#[derive(Default)]
pub(super) struct NativeEventLanes {
    lanes: Mutex<HashMap<String, UnboundedSender<NativeEvent>>>,
}

impl NativeEventLanes {
    pub(super) fn open<R: Runtime>(
        &self,
        window: WebviewWindow<R>,
        terminal_id: String,
    ) -> InputSink {
        let (sender, receiver) = unbounded_channel();
        self.lanes
            .lock()
            .unpoisoned()
            .insert(terminal_id.clone(), sender.clone());
        tauri::async_runtime::spawn(drain(window, terminal_id, receiver));
        Arc::new(move |event| {
            let _ = sender.send(NativeEvent::Input(event));
        })
    }

    pub(super) fn post<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        terminal_id: &str,
        event: NativeEvent,
    ) {
        if !is_wry_runtime::<R>() {
            deliver(window, terminal_id, event);
            return;
        }
        if let Some(sender) = self.lanes.lock().unpoisoned().get(terminal_id) {
            let _ = sender.send(event);
        }
    }

    pub(super) fn close(&self, terminal_id: &str) {
        self.lanes.lock().unpoisoned().remove(terminal_id);
    }
}

async fn drain<R: Runtime>(
    window: WebviewWindow<R>,
    terminal_id: String,
    mut receiver: UnboundedReceiver<NativeEvent>,
) {
    let mut target = (window, terminal_id);
    while let Some(first) = receiver.recv().await {
        let mut batch = vec![first];
        while let Ok(next) = receiver.try_recv() {
            batch.push(next);
        }
        let delivered = tauri::async_runtime::spawn_blocking(move || {
            for event in batch {
                deliver(&target.0, &target.1, event);
            }
            target
        })
        .await;
        match delivered {
            Ok(back) => target = back,
            Err(_) => {
                let _ =
                    crate::diagnostics::report("deliver gpu-terminal native events", "panicked");
                return;
            }
        }
    }
}

fn deliver<R: Runtime>(window: &WebviewWindow<R>, terminal_id: &str, event: NativeEvent) {
    let state = window.state::<GpuTerminalState>();
    match event {
        NativeEvent::Input(input) => dispatch_surface_input(
            window,
            state.manager(),
            state.renders(),
            state.scrolls(),
            terminal_id,
            input,
        ),
        NativeEvent::WindowResync {
            metrics,
            reconfigure_engine,
        } => super::apply_window_resync(window, &state, terminal_id, metrics, reconfigure_engine),
    }
}
