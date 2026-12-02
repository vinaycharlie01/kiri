//! Kai's native desktop views, on the Rune framework.
//!
//! A *driving adapter* in hexagonal terms: it turns clicks and keystrokes
//! into application use cases (`kai-application`) and renders their results
//! with `rune-kit` components. It never reaches an adapter, a socket or the
//! engine; the architecture test in `kai-testkit` enforces that.
//!
//! The state is [`Kai`]; [`app`] wires it into a Rune `App` (view, `poll`,
//! `setup`, keys), which `kai-desktop` runs and tests drive headless.

mod app;
mod containers;
pub mod create;
mod create_view;
pub mod inspector;
mod jobs;
mod keys;
pub mod model;
mod overview;
mod shell;
mod sync;
mod theme;

pub use app::{Kai, NOTICE_SECONDS, Notice, Options, Services};
pub use shell::nav_key;
pub use theme::ThemePreference;

use rune::{App, AppSpec};

/// The Rune app: Kai's state, built from `services`, with its view, poll and keys.
pub fn app(services: Services, options: Options) -> App<Kai> {
    let mut spec = AppSpec::new(
        "Kai",
        (1280.0, 820.0),
        || unreachable!("built by App::init"),
        shell::view,
    );
    spec.min_size = Some((900.0, 600.0));
    // Named states for `--snap --scene NAME` screenshots.
    spec.scenes = &[
        ("overview", |_| {}),
        ("containers", |s| s.show(model::Section::Containers)),
        ("create", |s| {
            s.show(model::Section::Containers);
            s.open_create(None);
            s.create_form.apply(create::Preset::Postgres);
        }),
    ];
    spec.setup = Some(|s: &mut Kai, waker| s.setup(waker));
    spec.poll = Some(|s: &mut Kai, now, tx| s.poll(now, tx));
    spec.on_key = Some(keys::on_key);
    App::new(spec).init(move || Kai::new(services, options))
}
