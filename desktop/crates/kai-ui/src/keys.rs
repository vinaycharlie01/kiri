//! Window shortcuts, as Rune chords: ⌘ on macOS, Ctrl elsewhere.

use rune::{Chord, Key, KeyEvent, Tx};

use crate::app::Kai;
use crate::model::Section;

const SECTIONS: [(&str, Section); 8] = [
    ("mod+1", Section::Overview),
    ("mod+2", Section::Containers),
    ("mod+3", Section::Settings),
    ("mod+,", Section::Settings),
    ("mod+4", Section::Images),
    ("mod+5", Section::Volumes),
    ("mod+6", Section::Networks),
    ("mod+7", Section::Logs),
];

/// `AppSpec::on_key`: keys no focused control took.
pub fn on_key(s: &mut Kai, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let chord = |spec: &str| Chord::parse(spec).is_ok_and(|c| c.matches_tx(ev, tx));
    if let Some((_, section)) = SECTIONS.iter().find(|(spec, _)| chord(spec)) {
        s.show(*section);
        return true;
    }
    if chord("mod+n") && s.is_connected() {
        s.show(Section::Containers);
        s.open_create(None);
        return true;
    }
    if chord("mod+k") {
        s.toggle_palette();
        return true;
    }
    if chord("mod+shift+a") {
        s.toggle_stopped();
        return true;
    }
    if chord("mod+r") {
        s.refresh();
        return true;
    }
    if matches!(ev.key, Key::Escape) && (s.confirm.is_some() || s.pending.is_some()) {
        s.cancel_confirm();
        s.cancel_pending();
        return true;
    }
    false
}
