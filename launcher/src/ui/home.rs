use std::time::Duration;

use dioxus::prelude::*;
use tracing::error;

use super::xr_toggle::XrToggle;
use crate::{
    process::ProcessState,
    update::app,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const HANDOFF_POLLS: usize = 10;
const HANDOFF_POLL_INTERVAL: Duration = Duration::from_millis(150);

#[component]
pub fn Home() -> Element {
    let mut launch_error = use_signal(|| None::<String>);
    let mut app_running = use_signal(|| crate::APP_PROCESS.is_running());

    use_coroutine(move |_: UnboundedReceiver<()>| async move {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let is_running = crate::APP_PROCESS.is_running();
            app_running.set(is_running);
        }
    });

    let mut handle_launch = move |_| match app::launch_app() {
        Ok(()) => {
            launch_error.set(None);
            app_running.set(true);

            spawn(async move {
                for _ in 0..HANDOFF_POLLS {
                    tokio::time::sleep(HANDOFF_POLL_INTERVAL).await;
                    match crate::APP_PROCESS.poll() {
                        ProcessState::Running => {}
                        ProcessState::Exited(status) if !status.success() => {
                            error!("App exited early with status: {status}");
                            app_running.set(false);
                            launch_error.set(Some(format!("app exited early ({status})")));
                            return;
                        }
                        ProcessState::Exited(_) | ProcessState::None => {
                            std::process::exit(0);
                        }
                    }
                }
                std::process::exit(0);
            });
        }
        Err(e) => {
            error!("Failed to launch app: {e:?}");
            launch_error.set(Some(e.to_string()));
        }
    };

    rsx! {
        button {
            class: if app_running() { "home-button running" } else { "home-button" },
            onclick: move |e| {
                if !app_running() {
                    handle_launch(e);
                }
            },
            {if app_running() { "Launching..." } else { "Enter" }}
        }

        XrToggle {}

        div { class: "error-slot",
            if let Some(ref err) = *launch_error.read() {
                div { class: "error", {err.as_str()} }
            }
        }

        div { class: "version",
            {
                app::installed_app_version().map_or_else(
                    || format!("launcher {VERSION} · app not found"),
                    |app_ver| format!("launcher {VERSION} · app {app_ver}")
                )
            }
        }
    }
}
