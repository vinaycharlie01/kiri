//! A small text form, without GPUI: fields, which one has focus, and what a
//! key press does. The volume and network dialogs use it; it is pure, so its
//! editing rules are unit-tested directly.

use gpui::KeyDownEvent;

/// What a field accepts as it is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    /// Names: letters, digits, `_`, `.`, `-` (what volume and network names allow).
    Name,
    /// Addresses and subnets: digits, hex letters, `.`, `:`, `/`.
    Address,
}

impl FieldKind {
    fn accepts(self, c: char) -> bool {
        match self {
            Self::Name => c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'),
            Self::Address => c.is_ascii_hexdigit() || matches!(c, '.' | ':' | '/'),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub label: &'static str,
    pub placeholder: &'static str,
    pub kind: FieldKind,
    pub value: String,
}

/// A form being filled in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormState {
    pub fields: Vec<Field>,
    pub focused: usize,
    /// The focused field is selected (⌘A): typing replaces it.
    pub selected_all: bool,
    /// An on/off option (the network dialog's "Internal").
    pub toggle: bool,
    /// What the last submit was refused for, shown in the dialog.
    pub error: Option<String>,
}

impl FormState {
    pub fn new(fields: &[(&'static str, &'static str, FieldKind)]) -> Self {
        Self {
            fields: fields
                .iter()
                .map(|&(label, placeholder, kind)| Field {
                    label,
                    placeholder,
                    kind,
                    value: String::new(),
                })
                .collect(),
            focused: 0,
            selected_all: false,
            toggle: false,
            error: None,
        }
    }

    pub fn value(&self, i: usize) -> &str {
        self.fields.get(i).map_or("", |f| f.value.as_str())
    }

    pub fn focused_value(&self) -> &str {
        self.value(self.focused)
    }

    pub fn focus(&mut self, i: usize) {
        if i < self.fields.len() {
            self.focused = i;
            self.selected_all = false;
        }
    }

    pub fn clear_focused(&mut self) {
        if let Some(f) = self.fields.get_mut(self.focused) {
            f.value.clear();
        }
        self.selected_all = false;
    }

    /// Types `text` into the focused field, keeping only what it accepts.
    pub fn insert(&mut self, text: &str) {
        if self.selected_all {
            self.clear_focused();
        }
        if let Some(f) = self.fields.get_mut(self.focused) {
            let kind = f.kind;
            f.value.extend(text.chars().filter(|c| kind.accepts(*c)));
        }
        self.error = None;
    }

    /// Applies a key press. Returns whether anything changed. Clipboard
    /// shortcuts other than paste are the caller's (it owns the clipboard).
    pub fn handle_key(&mut self, event: &KeyDownEvent, clipboard: Option<String>) -> bool {
        let key = event.keystroke.key.as_str();
        let platform = event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
        if platform {
            return match key {
                "v" => clipboard.is_some_and(|t| {
                    self.insert(t.trim());
                    true
                }),
                "a" => {
                    self.selected_all = true;
                    true
                }
                "backspace" | "delete" | "u" => {
                    self.clear_focused();
                    true
                }
                _ => false,
            };
        }
        match key {
            "backspace" | "delete" => {
                if self.selected_all {
                    self.clear_focused();
                } else if let Some(f) = self.fields.get_mut(self.focused) {
                    f.value.pop();
                }
                self.error = None;
                true
            }
            "tab" | "down" | "up" => {
                let n = self.fields.len().max(1);
                let back = key == "up" || (key == "tab" && event.keystroke.modifiers.shift);
                self.focused = if back {
                    (self.focused + n - 1) % n
                } else {
                    (self.focused + 1) % n
                };
                self.selected_all = false;
                true
            }
            _ => {
                let text = match &event.keystroke.key_char {
                    Some(ch) if !ch.chars().any(char::is_control) => ch.clone(),
                    _ if key.chars().count() == 1 => key.to_owned(),
                    _ => return false,
                };
                let before = self.focused_value().to_owned();
                self.insert(&text);
                self.focused_value() != before
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Keystroke, Modifiers};

    fn key(k: &str) -> KeyDownEvent {
        let mut keystroke = Keystroke::parse(k).unwrap();
        if keystroke.key.chars().count() == 1
            && !keystroke.modifiers.platform
            && !keystroke.modifiers.control
        {
            keystroke.key_char = Some(keystroke.key.clone());
        }
        KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: false,
        }
    }

    fn form() -> FormState {
        FormState::new(&[
            ("Name", "app-net", FieldKind::Name),
            ("Subnet", "172.28.0.0/16", FieldKind::Address),
        ])
    }

    fn typed(f: &mut FormState, s: &str) {
        for c in s.chars() {
            f.handle_key(&key(&c.to_string()), None);
        }
    }

    #[test]
    fn each_field_keeps_only_what_it_accepts() {
        let mut f = form();
        typed(&mut f, "my net!");
        assert_eq!(f.value(0), "mynet");
        f.handle_key(&key("tab"), None);
        typed(&mut f, "10.0.0.0/24 x");
        assert_eq!(f.value(1), "10.0.0.0/24");
    }

    #[test]
    fn tab_cycles_and_shift_tab_goes_back() {
        let mut f = form();
        f.handle_key(&key("tab"), None);
        assert_eq!(f.focused, 1);
        f.handle_key(&key("tab"), None);
        assert_eq!(f.focused, 0);
        f.handle_key(&key("shift-tab"), None);
        assert_eq!(f.focused, 1);
    }

    #[test]
    fn select_all_then_typing_replaces_and_paste_is_filtered() {
        let mut f = form();
        typed(&mut f, "old");
        let mut select = key("a");
        select.keystroke.modifiers = Modifiers {
            control: true,
            ..Default::default()
        };
        select.keystroke.key_char = None;
        f.handle_key(&select, None);
        typed(&mut f, "n");
        assert_eq!(f.value(0), "n");
        let mut paste = key("v");
        paste.keystroke.modifiers = Modifiers {
            control: true,
            ..Default::default()
        };
        paste.keystroke.key_char = None;
        f.handle_key(&paste, Some("  data/x \n".into()));
        assert_eq!(f.value(0), "ndatax");
    }

    #[test]
    fn backspace_deletes_and_clears_errors() {
        let mut f = form();
        typed(&mut f, "ab");
        f.error = Some("taken".into());
        f.handle_key(&key("backspace"), None);
        assert_eq!((f.value(0), f.error.is_none()), ("a", true));
    }
}
