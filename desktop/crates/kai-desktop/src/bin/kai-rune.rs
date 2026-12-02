//! `kai-rune`: Kai's desktop on the Rune framework, while it replaces the
//! GPUI build screen by screen (roadmap/rune-migration). Same engine, same
//! use cases; only the views differ.
//!
//!   kai-rune [Rune's own flags, e.g. --snap out.png]
//!
//! The engine is found as `kai` finds it (`KIRI_SOCKET`, the Linux service's
//! socket, or `~/.kiri/run/docker.sock`); `KAI_THEME=dark|light` picks the
//! appearance.

use kai_adapter_kiri::KiriEngine;
use kai_ui_rune::{Options, Services, ThemePreference};

fn main() -> std::process::ExitCode {
    let Some(engine) = KiriEngine::discover() else {
        eprintln!("cannot find Kiri's engine: HOME is not set; set KIRI_SOCKET");
        return std::process::ExitCode::FAILURE;
    };
    let kiri = std::env::var_os("KAI_KIRI_BIN")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_file());
    let w = kai_desktop::wire(engine, kiri);
    let services = Services {
        containers: w.containers,
        activity: w.activity,
        engine: w.engine,
        volumes: w.volumes,
        networks: w.networks,
        ports: w.ports,
    };
    let theme = match std::env::var("KAI_THEME").as_deref() {
        Ok("dark") => ThemePreference::Dark,
        Ok("light") => ThemePreference::Light,
        _ => ThemePreference::System,
    };
    kai_ui_rune::app(
        services,
        Options {
            theme,
            ..Options::default()
        },
    )
    .run();
    std::process::ExitCode::SUCCESS
}
