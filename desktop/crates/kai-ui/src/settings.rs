//! Settings: appearance, and what Kai knows about its engine (read from the
//! engine, never assumed), and the shortcuts.

use kai_application::EngineStatus;
use rune::{El, ScrollSpec, Spring, Tx, col, row, text};
use rune_kit::{Card, Kit, SegmentedControl};

use crate::app::Kai;
use crate::theme::ThemePreference;

const THEMES: [(ThemePreference, &str); 3] = [
    (ThemePreference::System, "System"),
    (ThemePreference::Dark, "Dark"),
    (ThemePreference::Light, "Light"),
];

pub const SHORTCUTS: [(&str, &str); 12] = [
    ("⌘K", "Command palette"),
    ("⌘1", "Overview"),
    ("⌘2", "Containers"),
    ("⌘4", "Images"),
    ("⌘5", "Volumes"),
    ("⌘6", "Networks"),
    ("⌘7", "Logs"),
    ("⌘3 or ⌘,", "Settings"),
    ("⌘N", "New container"),
    ("⌘R", "Refresh"),
    ("⌘⇧A", "Show or hide stopped containers"),
    ("Esc", "Cancel a confirmation or close a dialog"),
];

impl Kai {
    /// Switches the appearance; colours move on the calm spring, labels lead.
    pub fn set_theme(&mut self, theme: ThemePreference, tx: &mut Tx) {
        if self.options.theme != theme {
            self.options.theme = theme;
            tx.color_motion(Spring::new(0.4, 0.0));
        }
    }

    pub fn theme(&self) -> ThemePreference {
        self.options.theme
    }
}

pub fn view(s: &Kai, k: &Kit) -> El {
    let selected = THEMES.iter().position(|(t, _)| *t == s.theme());
    let labels: Vec<&str> = THEMES.iter().map(|(_, l)| *l).collect();
    let appearance = Card::new()
        .title("Appearance", None)
        .description("System follows your operating system's light or dark mode.")
        .child(
            SegmentedControl::new(&labels, selected)
                .label("Appearance")
                .on_pick(|s: &mut Kai, i: usize, tx: &mut Tx| s.set_theme(THEMES[i].0, tx))
                .build(k)
                .key("theme"),
        )
        .build(k)
        .key("settings-appearance");

    let mut facts: Vec<(&str, String)> = Vec::new();
    match &s.status {
        Some(EngineStatus::Connected(i)) => {
            facts.push((
                "Engine",
                if i.engine_version.is_empty() {
                    "Kiri".into()
                } else {
                    format!("Kiri {}", i.engine_version)
                },
            ));
            facts.push(("Docker API", i.api_version.clone()));
            facts.push(("Platform", format!("{}/{}", i.os, i.arch)));
        }
        Some(EngineStatus::Unreachable(why)) => {
            facts.push(("Engine", format!("Not running: {why}")))
        }
        None => facts.push(("Engine", "Connecting…".into())),
    }
    facts.push((
        "Starting the engine",
        s.services
            .engine
            .launcher_description()
            .unwrap_or_else(|| "Kai has no engine of its own to start; start Kiri yourself".into()),
    ));
    let mut engine = Card::new().title("Engine", None);
    for (i, (name, value)) in facts.into_iter().enumerate() {
        engine = engine.child(fact(&format!("engine-fact-{i}"), name, value, k));
    }

    let mut keys = Card::new()
        .title("Keyboard shortcuts", None)
        .description("⌘ is Ctrl on Linux and Windows.");
    for (key, what) in SHORTCUTS {
        keys = keys.child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(text(key).font(k.ty.mono).color(k.c.text_base).w(120.0))
                .child(text(what).font(k.ty.small).color(k.c.text_muted)),
        );
    }
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .key("settings")
                .w_full()
                .max_w(760.0)
                .padding(20.0)
                .gap(16.0)
                .child(appearance)
                .child(engine.build(k).key("settings-engine"))
                .child(keys.build(k).key("settings-shortcuts")),
        )
}

fn fact(key: &str, name: &str, value: String, k: &Kit) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .gap(12.0)
        .child(
            text(name.to_owned())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .w(160.0),
        )
        .child(
            text(value)
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap()
                .grow(1.0),
        )
}
