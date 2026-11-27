use dioxus::prelude::*;
use tracing::error;

use super::{
    app::Route,
    cells::Cells,
};
use crate::update::{
    UpdateStatus,
    launcher,
};

#[component]
pub fn SelfUpdate() -> Element {
    let nav = navigator();
    let mut status = use_signal(|| UpdateStatus::Checking);
    let (retry_tx, retry_rx) = use_hook(async_channel::unbounded::<()>);

    use_coroutine(move |_: UnboundedReceiver<()>| {
        let retry_rx = retry_rx.clone();
        async move {
            loop {
                status.set(UpdateStatus::Checking);
                let (tx, rx) = async_channel::unbounded();

                let handle = tokio::spawn(async move {
                    launcher::update_launcher_with_callback(move |s| {
                        let _ = tx.try_send(s);
                    })
                    .await
                });

                while let Ok(update_status) = rx.recv().await {
                    status.set(update_status);
                }

                match handle.await {
                    Ok(Ok(())) => {
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                        nav.push(Route::AppUpdate);
                        break;
                    }
                    Ok(Err(e)) => {
                        error!("Error updating launcher: {e:?}");
                        status.set(UpdateStatus::Error(format!("launcher update failed: {e}")));
                    }
                    Err(e) => {
                        error!("Task error: {e:?}");
                        status.set(UpdateStatus::Error(format!("launcher update failed: {e}")));
                    }
                }

                if retry_rx.recv().await.is_err() {
                    break;
                }
            }
        }
    });

    let status_text = match status() {
        UpdateStatus::Checking => "checking for updates...",
        UpdateStatus::Downloading { version, progress } => {
            return rsx! {
                div { class: "status",
                    Cells { progress }
                    {
                        progress.map_or_else(
                            || format!("downloading launcher v{version}..."),
                            |p| format!("downloading launcher v{version} ({p:.0}%)")
                        )
                    }
                }
            };
        }
        UpdateStatus::UpToDate => "launcher up to date",
        UpdateStatus::UpdatedNeedsRestart => "launcher updated, restarting...",
        UpdateStatus::Offline => {
            return rsx! {
                div { class: "status", "offline, skipping update" }
                button {
                    class: "nav-button",
                    onclick: move |_| {
                        nav.push(Route::AppUpdate);
                    },
                    "Continue"
                }
            };
        }
        UpdateStatus::Error(ref e) => {
            return rsx! {
                div { class: "error", {e.as_str()} }
                div { class: "button-stack",
                    button {
                        class: "nav-button",
                        onclick: move |_| {
                            let _ = retry_tx.try_send(());
                        },
                        "Retry"
                    }
                    button {
                        class: "nav-button",
                        onclick: move |_| {
                            nav.push(Route::AppUpdate);
                        },
                        "Continue Anyway"
                    }
                }
            };
        }
    };

    rsx! {
        div { class: "status",
            Cells { progress: None }
            {status_text}
        }
    }
}
