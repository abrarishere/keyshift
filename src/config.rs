use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::PathBuf};

pub const DEFAULT_CONFIG: &str = include_str!("../config/default.json");

/// Outputs that are written by name instead of as a single character.
pub const NAMED_KEYS: [&str; 14] = [
    "Enter", "Backspace", "Escape", "Tab", "Space", "Delete", "Left", "Right", "Up", "Down", "Home",
    "End", "PageUp", "PageDown",
];

/// Overlay colours that can be overridden, in the order the overlay reads them.
pub const COLOR_NAMES: [&str; 7] =
    ["background", "key", "number", "unused", "text", "muted", "accent"];

pub type Layer = BTreeMap<String, String>;

#[derive(Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub active_layer: String,
    pub toggle_shortcut: String,
    pub next_layer_shortcut: String,
    pub overlay: OverlayConfig,
    pub layers: BTreeMap<String, Layer>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            active_layer: "number".into(),
            toggle_shortcut: "Ctrl+Alt+N".into(),
            next_layer_shortcut: "Ctrl+Alt+L".into(),
            overlay: OverlayConfig::default(),
            layers: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(default)]
pub struct OverlayConfig {
    pub enabled: bool,
    pub duration_ms: u32,
    /// top-left, top-center, top-right, bottom-left, bottom-center, bottom-right
    pub position: String,
    /// dark, light or auto (follow Windows)
    pub theme: String,
    /// Percent, 30 to 100.
    pub opacity: u8,
    /// Size multiplier, 0.7 to 2.0.
    pub scale: f32,
    /// Name to "#RRGGBB". An empty string keeps the theme's colour.
    pub colors: BTreeMap<String, String>,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            duration_ms: 1100,
            position: "bottom-right".into(),
            theme: "dark".into(),
            opacity: 96,
            scale: 1.0,
            colors: BTreeMap::new(),
        }
    }
}

impl Config {
    pub fn load() -> Result<Self, String> {
        let path = config_path()?;
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_CONFIG.to_owned(),
            Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
        };
        Self::parse(&raw).map_err(|e| format!("Problem in {}:\n\n{e}", path.display()))
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        // Notepad may save a byte-order mark, which JSON does not allow.
        let mut cfg: Self =
            serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&mut self) -> Result<(), String> {
        for layer in self.layers.values_mut() {
            *layer = std::mem::take(layer)
                .into_iter()
                .filter(|(key, value)| valid_key(key) && valid_output(value))
                .map(|(key, value)| (key.to_ascii_uppercase(), value))
                .collect();
        }
        self.layers.retain(|_, layer| !layer.is_empty());

        let Some(first) = self.layers.keys().next() else {
            return Err("No layer has any usable key mapping.".into());
        };
        if !self.layers.contains_key(&self.active_layer) {
            self.active_layer = first.clone();
        }

        self.overlay.duration_ms = self.overlay.duration_ms.clamp(150, 5000);
        self.overlay.opacity = self.overlay.opacity.clamp(30, 100);
        self.overlay.scale = self.overlay.scale.clamp(0.7, 2.0);
        for (name, value) in &self.overlay.colors {
            if !COLOR_NAMES.contains(&name.as_str()) {
                return Err(format!("Unknown color \"{name}\". Use: {}", COLOR_NAMES.join(", ")));
            }
            if !value.is_empty() && parse_color(value).is_none() {
                return Err(format!("Color \"{name}\" must look like #4F9CFF, not \"{value}\"."));
            }
        }
        Ok(())
    }
}

/// "#RRGGBB" to a Windows COLORREF (0x00BBGGRR).
pub fn parse_color(text: &str) -> Option<u32> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = u32::from_str_radix(hex, 16).ok()?;
    Some(rgb.swap_bytes() >> 8)
}

fn valid_key(key: &str) -> bool {
    matches!(key.as_bytes(), [b] if b.is_ascii_alphabetic() || b";,./".contains(b))
}

fn valid_output(value: &str) -> bool {
    NAMED_KEYS.contains(&value) || matches!(value.as_bytes(), [b] if b.is_ascii_graphic())
}

pub fn config_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(exe.with_file_name("keyshift.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_keeps_every_mapping() {
        let cfg = Config::parse(DEFAULT_CONFIG).unwrap();
        assert_eq!(cfg.layers["number"].len(), 26);
    }

    #[test]
    fn old_style_config_still_loads() {
        let cfg = Config::parse(
            "\u{feff}{\"active_layer\":\"gone\",\"layers\":{\"x\":{\"a\":\"1\",\",\":\"Enter\",\"?\":\"2\",\"b\":\"long\"}}}",
        )
        .unwrap();
        assert_eq!(cfg.active_layer, "x");
        assert_eq!(cfg.layers["x"].len(), 2);
        assert_eq!(cfg.next_layer_shortcut, "Ctrl+Alt+L");
    }

    #[test]
    fn colors_are_checked() {
        assert_eq!(parse_color("#112233"), Some(0x0033_2211));
        let with = |c: &str| {
            format!("{{\"overlay\":{{\"colors\":{{{c}}}}},\"layers\":{{\"x\":{{\"a\":\"1\"}}}}}}")
        };
        assert!(Config::parse(&with("\"accent\":\"\"")).is_ok());
        assert!(Config::parse(&with("\"accent\":\"blue\"")).is_err());
        assert!(Config::parse(&with("\"acent\":\"#000000\"")).is_err());
    }

    #[test]
    fn empty_config_is_rejected() {
        assert!(Config::parse("{}").is_err());
    }
}
