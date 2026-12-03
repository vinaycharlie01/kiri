//! `kai`: the Kai desktop application.
//!
//! This is the composition root: the one place that knows concrete adapters.
//! It builds them, hands them to the use cases as ports, and opens the native
//! window. Swapping the engine (or any other adapter) is a change here only.
//!
//!   kai [--socket PATH] [--kiri PATH] [--theme system|dark|light] [-- RUNE FLAGS]
//!
//! The window is drawn by Rune (`kai-ui`). Arguments after `--` go to Rune,
//! for its headless tooling: `kai -- --snap overview.png --at 1.5 --settle`.
//!
//! Without `--socket`, Kai finds Kiri's engine the way Kiri's own tools do:
//! `KIRI_SOCKET`, the Linux service's socket, or `~/.kiri/run/docker.sock`.
//!
//! The one-app install: Kai.app carries Kiri's engine as `kiri`, beside
//! Kai's own executable in Contents/MacOS. When the engine is not running,
//! Kai starts that one. `--kiri PATH` (or `KAI_KIRI_BIN`) names another.

use std::path::PathBuf;
use std::time::SystemTime;

use kai_adapter_kiri::KiriEngine;
use kai_ui::{Options, Services, ThemePreference};

/// The product's name, in one place: the fork's own brand, kept separate
/// from upstream Kiri's (see docs/ai-platform/IMPLEMENTATION_ROADMAP.md).
const PRODUCT: &str = "Kai";

const USAGE: &str =
    "usage: kai [--socket PATH] [--kiri PATH] [--theme system|dark|light] [-- RUNE FLAGS]";

/// What the command line asks for.
struct Args {
    engine: KiriEngine,
    /// The `kiri` binary Kai may start, if any.
    kiri: Option<PathBuf>,
    theme: ThemePreference,
    /// Everything after `--`, for Rune.
    rune: Vec<String>,
}

/// The engine Kai ships with: `--kiri`, else `KAI_KIRI_BIN`, else `kiri`
/// beside Kai's own executable (Kai.app/Contents/MacOS/kiri).
fn bundled_kiri(
    flag: Option<PathBuf>,
    env: Option<PathBuf>,
    exe: Option<PathBuf>,
) -> Option<PathBuf> {
    flag.or(env)
        .or_else(|| exe.and_then(|e| Some(e.parent()?.join("kiri"))))
        .filter(|p| p.is_file())
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let (mut socket, mut kiri, mut theme) = (None, None, ThemePreference::System);
    let (ours, rune) = match args.iter().position(|a| a == "--") {
        Some(i) => (&args[..i], args[i + 1..].to_vec()),
        None => (args, Vec::new()),
    };
    let mut it = ours.iter();
    while let Some(flag) = it.next() {
        let value = it
            .next()
            .ok_or_else(|| format!("{USAGE}\n({flag} needs a value)"))?;
        match flag.as_str() {
            "--socket" => socket = Some(value.clone()),
            "--kiri" => kiri = Some(PathBuf::from(value)),
            "--theme" => {
                theme = ThemePreference::parse(value)
                    .ok_or_else(|| format!("{USAGE}\n(unknown theme: {value})"))?
            }
            _ => return Err(format!("{USAGE}\n(unknown option: {flag})")),
        }
    }
    let engine = match socket {
        Some(path) => KiriEngine::at(path),
        None => KiriEngine::discover().ok_or_else(|| {
            "cannot find Kiri's engine: HOME is not set; pass --socket PATH".to_owned()
        })?,
    };
    let kiri = bundled_kiri(
        kiri,
        std::env::var_os("KAI_KIRI_BIN").map(PathBuf::from),
        std::env::current_exe()
            .ok()
            .and_then(|e| e.canonicalize().ok()),
    );
    Ok(Args {
        engine,
        kiri,
        theme,
        rune,
    })
}

fn services(engine: KiriEngine, kiri: Option<PathBuf>) -> Services {
    let w = kai_desktop::wire(engine, kiri);
    Services {
        containers: w.containers,
        activity: w.activity,
        engine: w.engine,
        volumes: w.volumes,
        networks: w.networks,
        ports: w.ports,
    }
}

/// Kai's own log: `~/Library/Logs/Kai/kai.log` on a Mac, where Console.app
/// shows it, else `~/.kiri/kai.log`. Opened from Finder or the Dock, Kai has
/// no terminal, so whatever stops it at start must be written here.
fn log_path() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(if cfg!(target_os = "macos") {
        home.join("Library/Logs/Kai/kai.log")
    } else {
        home.join(".kiri/kai.log")
    })
}

/// One line on stderr and in Kai's log. Never fails: logging is best effort.
fn log(line: &str) {
    eprintln!("kai: {line}");
    let Some(path) = log_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = writeln!(f, "{secs} {line}");
    }
}

/// The arguments Kai reads. macOS may add `-psn_0_<n>` (a process serial
/// number) when LaunchServices opens an app, notably after the first-launch
/// security check: it is not ours, and must not stop Kai opening.
fn our_args(raw: impl Iterator<Item = String>) -> Vec<String> {
    raw.filter(|a| !a.starts_with("-psn_")).collect()
}

fn main() -> std::process::ExitCode {
    // A panic is logged before the default hook prints it (to no terminal,
    // when opened from Finder).
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log(&format!("crashed: {info}"));
        default_hook(info);
    }));
    let args = our_args(std::env::args().skip(1));
    log(&format!(
        "starting {} {} from {}",
        PRODUCT,
        env!("CARGO_PKG_VERSION"),
        std::env::current_exe().map_or_else(|_| "?".into(), |e| e.display().to_string())
    ));
    let Args {
        engine,
        kiri,
        theme,
        rune,
    } = match parse_args(&args) {
        Ok(a) => a,
        Err(e) => {
            log(&e);
            return std::process::ExitCode::FAILURE;
        }
    };
    log(&format!(
        "engine at {}; {}",
        engine.socket().display(),
        kiri.as_ref().map_or_else(
            || "no bundled engine to start".to_owned(),
            |k| format!("may start {}", k.display())
        )
    ));
    let services = services(engine, kiri);
    let options = Options {
        theme,
        ..Options::default()
    };
    if let Err(e) = kai_ui::app(services, options).args(rune).try_run() {
        log(&format!("cannot open a window: {e}"));
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Result<Args, String> {
        parse_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn socket_and_theme_can_be_given() {
        let a = args(&["--theme", "dark", "--socket", "/tmp/k.sock"]).unwrap();
        assert_eq!(a.engine.socket(), std::path::Path::new("/tmp/k.sock"));
        assert_eq!(a.theme, ThemePreference::Dark);
    }

    #[test]
    fn the_bundled_engine_is_found_beside_kai_unless_named() {
        let dir = std::env::temp_dir().join(format!("kai-bundle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (kai, kiri, other) = (dir.join("kai"), dir.join("kiri"), dir.join("other-kiri"));
        std::fs::write(&kiri, "").unwrap();
        std::fs::write(&other, "").unwrap();
        assert_eq!(
            bundled_kiri(None, None, Some(kai.clone())),
            Some(kiri.clone())
        );
        assert_eq!(
            bundled_kiri(Some(other.clone()), None, Some(kai.clone())),
            Some(other.clone())
        );
        assert_eq!(
            bundled_kiri(None, Some(other.clone()), Some(kai.clone())),
            Some(other)
        );
        std::fs::remove_file(&kiri).unwrap();
        assert_eq!(
            bundled_kiri(None, None, Some(kai)),
            None,
            "no engine beside Kai: nothing to start"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn macos_process_serial_numbers_are_ignored() {
        let raw = ["-psn_0_1234567", "--theme", "dark"].map(String::from);
        assert_eq!(our_args(raw.into_iter()), ["--theme", "dark"]);
        let a = args(
            &our_args(["-psn_0_42".to_owned()].into_iter())
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        );
        assert!(a.is_ok(), "a Finder launch must not be a usage error");
    }

    #[test]
    fn arguments_after_a_double_dash_are_runes() {
        let a = args(&["--theme", "light", "--", "--snap", "out.png"]).unwrap();
        assert_eq!(a.theme, ThemePreference::Light);
        assert_eq!(a.rune, ["--snap", "out.png"]);
    }

    #[test]
    fn bad_arguments_print_usage() {
        for bad in [&["--nope", "x"][..], &["--theme", "blue"], &["--socket"]] {
            assert!(args(bad).err().unwrap().starts_with("usage:"), "{bad:?}");
        }
    }
}
