//! Desktop window (feature `gui`, see docs/gui). A third front-end over
//! `core`, next to `ui/` and `cli`: it only consumes `core`.
//!
//! Long jobs run on a plain thread and report through a `Send + Sync`
//! signal, so the window never blocks while the disk is walked.

use crate::core::scanner::scan_directory;
use crate::ui::style::format_size;
use dioxus::prelude::*;
use std::path::PathBuf;

/// Write progress to the window every this many files, not on every file:
/// one re-render per file would flood the webview on large folders.
const PROGRESS_EVERY: usize = 250;

#[derive(Clone, PartialEq)]
enum Scan {
    Idle,
    Running {
        folder: PathBuf,
        seen: usize,
    },
    Done {
        folder: PathBuf,
        files: usize,
        bytes: u64,
    },
    Failed(String),
}

pub fn launch() {
    use dioxus::desktop::{Config, WindowBuilder};
    dioxus::LaunchBuilder::desktop()
        .with_cfg(Config::new().with_window(WindowBuilder::new().with_title("OxideClean")))
        .launch(App);
}

#[component]
fn App() -> Element {
    let mut scan = use_signal_sync(|| Scan::Idle);
    let busy = matches!(*scan.read(), Scan::Running { .. });

    let mut start = move |folder: PathBuf| {
        scan.set(Scan::Running {
            folder: folder.clone(),
            seen: 0,
        });
        std::thread::spawn(move || {
            let progress = |done: usize, _total: usize| {
                if done.is_multiple_of(PROGRESS_EVERY) {
                    // `Progress` is `Fn`; a signal is `Copy`, so write to a copy
                    let mut scan = scan;
                    scan.set(Scan::Running {
                        folder: folder.clone(),
                        seen: done,
                    });
                }
            };
            scan.set(match scan_directory(&folder, &progress) {
                Ok(files) => Scan::Done {
                    bytes: files.iter().map(|f| f.size_bytes).sum(),
                    files: files.len(),
                    folder,
                },
                Err(err) => Scan::Failed(format!("No se pudo leer la carpeta: {err}")),
            });
        });
    };

    rsx! {
        main { style: "font-family: -apple-system, system-ui; padding: 24px;",
            h1 { "OxideClean" }
            label {
                "Elegir carpeta… "
                input {
                    r#type: "file",
                    directory: true,
                    disabled: busy,
                    onchange: move |evt| {
                        if let Some(file) = evt.files().first() {
                            start(file.path());
                        }
                    },
                }
            }
            match &*scan.read() {
                Scan::Idle => rsx! { p { "Elige una carpeta para revisarla." } },
                Scan::Running { folder, seen } => rsx! {
                    p { "Revisando {folder.display()}…" }
                    progress {}
                    p { "{seen} archivos vistos" }
                },
                Scan::Done { folder, files, bytes } => rsx! {
                    p { "{folder.display()}" }
                    p { "{files} archivos · {format_size(*bytes)}" }
                },
                Scan::Failed(msg) => rsx! { p { role: "alert", "{msg}" } },
            }
        }
    }
}
