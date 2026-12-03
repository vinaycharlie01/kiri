//! The command palette (⌘K): one field and the matching sections, actions
//! and containers in a `rune-kit` `PopupList`. Arrows move, Return picks.
//! Search is the application's (`SearchService`); it is in memory and
//! instant, so it runs on each keystroke.

use kai_application::SearchService;
use kai_domain::{ContainerId, QuickAction, SearchItem};
use rune::{El, Key, KeyEvent, TextEdit, Tx};
use rune_kit::{Dialog, Kit, PopupItem, PopupList, TextInput};

use crate::app::Kai;
use crate::model::Section;

/// A field that takes keyboard focus when it shows: the runtime focuses a
/// field whose model says so.
pub fn focused(text: &str) -> TextEdit {
    let mut edit = TextEdit::new(text);
    edit.focused = true;
    edit
}

#[derive(Clone, Debug)]
pub struct Palette {
    pub query: TextEdit,
    pub active: usize,
}

/// The section a navigation result opens; planned sections have no screen
/// and are not offered.
fn section(id: &str) -> Option<Section> {
    Some(match id {
        "nav:overview" => Section::Overview,
        "nav:containers" => Section::Containers,
        "nav:images" => Section::Images,
        "nav:volumes" => Section::Volumes,
        "nav:networks" => Section::Networks,
        "nav:logs" => Section::Logs,
        "nav:settings" => Section::Settings,
        _ => return None,
    })
}

fn action(id: &str) -> Option<QuickAction> {
    QuickAction::ALL
        .iter()
        .copied()
        .find(|a| id == format!("action:{a:?}"))
}

impl Kai {
    /// What the palette offers for its query.
    pub fn palette_results(&self) -> Vec<SearchItem> {
        let Some(p) = &self.palette else {
            return Vec::new();
        };
        SearchService::search(&p.query.text, &self.list.containers)
            .into_iter()
            .filter(|i| !i.id.starts_with("nav:") || section(&i.id).is_some())
            .filter(|i| {
                action(&i.id) != Some(QuickAction::StartEngine)
                    || (!self.is_connected() && self.can_start_engine())
            })
            .collect()
    }

    pub fn toggle_palette(&mut self) {
        self.palette = match self.palette {
            Some(_) => None,
            None => Some(Palette {
                query: focused(""),
                active: 0,
            }),
        };
    }

    pub fn close_palette(&mut self) {
        self.palette = None;
    }

    /// Moves the highlight, staying inside the results.
    pub fn palette_move(&mut self, by: isize) {
        let n = self.palette_results().len();
        if let Some(p) = &mut self.palette {
            p.active = if n == 0 {
                0
            } else {
                (p.active as isize + by).clamp(0, n as isize - 1) as usize
            };
        }
    }

    /// Runs a result: opens a section, runs an action, or inspects a container.
    pub fn palette_choose(&mut self, id: &str) {
        self.palette = None;
        if let Some(s) = section(id) {
            self.show(s);
        } else if let Some(a) = action(id) {
            match a {
                QuickAction::Refresh => self.refresh(),
                QuickAction::ToggleStopped => self.toggle_stopped(),
                QuickAction::StartEngine => self.start_engine(),
            }
        } else if let Some(cid) = id
            .strip_prefix("container:")
            .and_then(|c| ContainerId::new(c).ok())
        {
            self.show(Section::Containers);
            if self.inspector.id() != Some(&cid) {
                self.inspect(cid);
            }
        }
    }

    pub fn palette_choose_active(&mut self) {
        let active = self.palette.as_ref().map_or(0, |p| p.active);
        if let Some(item) = self.palette_results().get(active) {
            let id = item.id.clone();
            self.palette_choose(&id);
        }
    }
}

/// Arrows and Return inside the field; everything else types.
fn on_key(s: &mut Kai, ev: &KeyEvent, _: &mut Tx) -> bool {
    match ev.key {
        Key::Down => s.palette_move(1),
        Key::Up => s.palette_move(-1),
        Key::Enter => s.palette_choose_active(),
        _ => return false,
    }
    true
}

pub fn build(s: &Kai, k: &Kit, layer: &mut Vec<El>) {
    let Some(p) = &s.palette else { return };
    let results = s.palette_results();
    let items = results.iter().map(|r| {
        let mut item = PopupItem::new(r.id.clone(), r.title.clone());
        if let Some(sub) = &r.subtitle {
            item = item.description(sub.clone());
        }
        item
    });
    let list = PopupList::<Kai>::new("palette-list", "palette-query")
        .items(items)
        .active(Some(p.active.min(results.len().saturating_sub(1))))
        .empty_message("Nothing matches")
        .label("Results")
        .on_active(|s: &mut Kai, i| {
            if let Some(p) = &mut s.palette {
                p.active = i;
            }
        })
        .on_choose(|s: &mut Kai, id: &str, _| s.palette_choose(id))
        .build_list(k);
    let field = TextInput::new(&p.query)
        .label("Search")
        .placeholder("Search sections, actions and containers")
        .width(None)
        .on_edit(|s: &mut Kai| {
            &mut s
                .palette
                .as_mut()
                .expect("palette open while its field edits")
                .query
        })
        .on_change(|s: &mut Kai, _| {
            if let Some(p) = &mut s.palette {
                p.active = 0;
            }
        })
        .on_key(on_key)
        .build(k)
        .key("palette-query");
    Dialog::new("palette", "Go to")
        .open(true)
        .width(560.0)
        .fit()
        .on_close(|s: &mut Kai| s.close_palette())
        .child(
            rune::col()
                .w_full()
                .padding(12.0)
                .gap(8.0)
                .child(field)
                .child(list.max_h(380.0)),
        )
        .build(k, layer);
}
