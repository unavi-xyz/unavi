use dioxus::prelude::*;
use tracing::error;

use super::{
    app::Route,
    cells::Cells,
};
use crate::update::{
    UpdateStatus,
    app,
};

#[component]
pub fn AppUpdate() -> Element {
    let nav = navigator();
    let mut update_status = use_signal(|| None::<UpdateStatus>);
    let (retry_tx, retry_rx) = use_hook(async_channel::unbounded::<()>);

    use_coroutine(move |_: UnboundedReceiver<()>| {
        let retry_rx = retry_rx.clone();
        async move {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;

            loop {
                update_status.set(Some(UpdateStatus::Checking));
                let (tx, rx) = async_channel::unbounded();

                let handle = tokio::spawn(async move {
                    app::update_app_with_callback(move |s| {
                        let _ = tx.try_send(s);
                    })
                    .await
                });

                while let Ok(status) = rx.recv().await {
                    update_status.set(Some(status));
                }

                match handle.await {
                    Ok(Ok(())) => {
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                        nav.push(Route::Home);
                        break;
                    }
                    Ok(Err(e)) => {
                        error!("Error checking app updates: {e:?}");
                        update_status.set(Some(UpdateStatus::Error(format!(
                            "app update failed: {e}"
                        ))));
                    }
                    Err(e) => {
                        error!("Task error: {e:?}");
                        update_status.set(Some(UpdateStatus::Error(format!(
                            "app update failed: {e}"
                        ))));
                    }
                }

                if retry_rx.recv().await.is_err() {
                    break;
                }
            }
        }
    });

    let status_text = match update_status.read().as_ref() {
        Some(UpdateStatus::Checking) | None => "checking for updates...",
        Some(UpdateStatus::Downloading { version, progress }) => {
            return rsx! {
                div { class: "status",
                    Cells { progress: *progress }
                    {
                        progress.map_or_else(
                            || format!("downloading v{version}..."),
                            |p| format!("downloading v{version} ({p:.0}%)")
                        )
                    }
                }
            };
        }
        Some(UpdateStatus::UpToDate) => "app up to date",
        Some(UpdateStatus::UpdatedNeedsRestart) => "app updated successfully",
        Some(UpdateStatus::Offline) => {
            return rsx! {
                div { class: "status", "offline, skipping update" }
                button {
                    class: "nav-button",
                    onclick: move |_| {
                        nav.push(Route::Home);
                    },
                    "Continue"
                }
            };
        }
        Some(UpdateStatus::Error(e)) => {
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
                            nav.push(Route::Home);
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
