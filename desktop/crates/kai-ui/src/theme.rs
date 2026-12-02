//! Kai's look, as a `rune-kit` theme: one palette seed per appearance, from
//! which the kit derives every layer, border, hover and text colour.

use rune::{Color, oklch};
use rune_kit::{Kit, PaletteSeed};

/// Dark, light, or follow the operating system.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    /// `system`, `dark` or `light`, as given on the command line.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "system" => Some(Self::System),
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }

    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

/// Kai's accent: a calm teal, readable on both backgrounds.
fn accent(dark: bool) -> Color {
    if dark {
        oklch(0.74, 0.12, 190.0)
    } else {
        oklch(0.55, 0.12, 195.0)
    }
}

/// Both kits, built once: the views pick one per frame.
#[derive(Debug)]
pub struct Kits {
    light: Kit,
    dark: Kit,
}

impl Default for Kits {
    fn default() -> Self {
        let seed = |dark: bool| PaletteSeed {
            bg: if dark {
                oklch(0.18, 0.01, 250.0)
            } else {
                oklch(0.985, 0.003, 250.0)
            },
            fg: if dark {
                oklch(0.94, 0.005, 250.0)
            } else {
                oklch(0.22, 0.01, 250.0)
            },
            accent: accent(dark),
        };
        Self {
            light: Kit::from_palette(seed(false)),
            dark: Kit::from_palette(seed(true)),
        }
    }
}

impl Kits {
    pub fn get(&self, dark: bool) -> &Kit {
        if dark { &self.dark } else { &self.light }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preference_decides_unless_it_follows_the_system() {
        assert!(ThemePreference::System.is_dark(true));
        assert!(!ThemePreference::System.is_dark(false));
        assert!(ThemePreference::Dark.is_dark(false));
        assert!(!ThemePreference::Light.is_dark(true));
    }

    #[test]
    fn the_two_kits_differ() {
        let k = Kits::default();
        assert_ne!(k.get(true).c.bg_base, k.get(false).c.bg_base);
    }
}
