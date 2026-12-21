use std::collections::BTreeMap;

use eframe::egui::{Key, Modifiers};

use crate::platform::events::GlobalHotkeySpec;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ShortcutAction {
    PlayPause,
    SeekBack5,
    SeekForward5,
    SeekBack10,
    SeekForward10,
    SeekStart,
    SeekEnd,
    VolumeUp,
    VolumeDown,
    ToggleMute,
    ToggleFullscreen,
    ToggleCaptions,
    SpeedDown,
    SpeedUp,
    FrameBack,
    FrameForward,
    Screenshot,
    NextQueue,
    PrevQueue,
    PrevChapter,
    NextChapter,
    NavBack,
    NavForward,
    FocusSearch,
    TogglePip,
    ToggleMiniPlayer,
    ToggleAudioOnly,
    ToggleAlwaysOnTop,
}

impl ShortcutAction {
    pub const ALL: [Self; 28] = [
        Self::PlayPause,
        Self::SeekBack5,
        Self::SeekForward5,
        Self::SeekBack10,
        Self::SeekForward10,
        Self::SeekStart,
        Self::SeekEnd,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::ToggleMute,
        Self::ToggleFullscreen,
        Self::ToggleCaptions,
        Self::SpeedDown,
        Self::SpeedUp,
        Self::FrameBack,
        Self::FrameForward,
        Self::Screenshot,
        Self::NextQueue,
        Self::PrevQueue,
        Self::PrevChapter,
        Self::NextChapter,
        Self::NavBack,
        Self::NavForward,
        Self::FocusSearch,
        Self::TogglePip,
        Self::ToggleMiniPlayer,
        Self::ToggleAudioOnly,
        Self::ToggleAlwaysOnTop,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::PlayPause => "play_pause",
            Self::SeekBack5 => "seek_back_5",
            Self::SeekForward5 => "seek_forward_5",
            Self::SeekBack10 => "seek_back_10",
            Self::SeekForward10 => "seek_forward_10",
            Self::SeekStart => "seek_start",
            Self::SeekEnd => "seek_end",
            Self::VolumeUp => "volume_up",
            Self::VolumeDown => "volume_down",
            Self::ToggleMute => "toggle_mute",
            Self::ToggleFullscreen => "toggle_fullscreen",
            Self::ToggleCaptions => "toggle_captions",
            Self::SpeedDown => "speed_down",
            Self::SpeedUp => "speed_up",
            Self::FrameBack => "frame_back",
            Self::FrameForward => "frame_forward",
            Self::Screenshot => "screenshot",
            Self::NextQueue => "next_queue",
            Self::PrevQueue => "prev_queue",
            Self::PrevChapter => "prev_chapter",
            Self::NextChapter => "next_chapter",
            Self::NavBack => "nav_back",
            Self::NavForward => "nav_forward",
            Self::FocusSearch => "focus_search",
            Self::TogglePip => "toggle_pip",
            Self::ToggleMiniPlayer => "toggle_miniplayer",
            Self::ToggleAudioOnly => "toggle_audio_only",
            Self::ToggleAlwaysOnTop => "toggle_always_on_top",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PlayPause => "Play / Pause",
            Self::SeekBack5 => "Seek Back 5s",
            Self::SeekForward5 => "Seek Forward 5s",
            Self::SeekBack10 => "Seek Back 10s",
            Self::SeekForward10 => "Seek Forward 10s",
            Self::SeekStart => "Jump to Start",
            Self::SeekEnd => "Jump Near End",
            Self::VolumeUp => "Volume Up (+5%)",
            Self::VolumeDown => "Volume Down (-5%)",
            Self::ToggleMute => "Mute / Unmute",
            Self::ToggleFullscreen => "Toggle Fullscreen",
            Self::ToggleCaptions => "Toggle Captions",
            Self::SpeedDown => "Decrease Speed",
            Self::SpeedUp => "Increase Speed",
            Self::FrameBack => "Previous Frame",
            Self::FrameForward => "Next Frame",
            Self::Screenshot => "Capture Screenshot",
            Self::NextQueue => "Next in Queue",
            Self::PrevQueue => "Previous in Queue",
            Self::PrevChapter => "Previous Chapter",
            Self::NextChapter => "Next Chapter",
            Self::NavBack => "Navigate Back",
            Self::NavForward => "Navigate Forward",
            Self::FocusSearch => "Focus Search Bar",
            Self::TogglePip => "Toggle Picture-in-Picture",
            Self::ToggleMiniPlayer => "Toggle Mini-Player (I)",
            Self::ToggleAudioOnly => "Toggle Audio-Only Mode",
            Self::ToggleAlwaysOnTop => "Toggle Always on Top",
        }
    }

    pub fn default_combo(self) -> KeyCombo {
        let plain = |key| KeyCombo {
            key,
            ctrl: false,
            alt: false,
            shift: false,
        };
        let shift = |key| KeyCombo {
            key,
            ctrl: false,
            alt: false,
            shift: true,
        };
        let alt = |key| KeyCombo {
            key,
            ctrl: false,
            alt: true,
            shift: false,
        };
        let ctrl = |key| KeyCombo {
            key,
            ctrl: true,
            alt: false,
            shift: false,
        };
        match self {
            Self::PlayPause => plain(Key::Space),
            Self::SeekBack5 => plain(Key::ArrowLeft),
            Self::SeekForward5 => plain(Key::ArrowRight),
            Self::SeekBack10 => plain(Key::J),
            Self::SeekForward10 => plain(Key::L),
            Self::SeekStart => plain(Key::Home),
            Self::SeekEnd => plain(Key::End),
            Self::VolumeUp => plain(Key::ArrowUp),
            Self::VolumeDown => plain(Key::ArrowDown),
            Self::ToggleMute => plain(Key::M),
            Self::ToggleFullscreen => plain(Key::F),
            Self::ToggleCaptions => plain(Key::C),
            Self::SpeedDown => plain(Key::OpenBracket),
            Self::SpeedUp => plain(Key::CloseBracket),
            Self::FrameBack => plain(Key::Comma),
            Self::FrameForward => plain(Key::Period),
            Self::Screenshot => plain(Key::S),
            Self::NextQueue => shift(Key::N),
            Self::PrevQueue => shift(Key::P),
            Self::PrevChapter => shift(Key::ArrowLeft),
            Self::NextChapter => shift(Key::ArrowRight),
            Self::NavBack => alt(Key::ArrowLeft),
            Self::NavForward => alt(Key::ArrowRight),
            Self::FocusSearch => ctrl(Key::F),
            Self::TogglePip => KeyCombo {
                key: Key::P,
                ctrl: true,
                alt: false,
                shift: true,
            },
            Self::ToggleMiniPlayer => plain(Key::I),
            Self::ToggleAudioOnly => KeyCombo {
                key: Key::A,
                ctrl: true,
                alt: false,
                shift: true,
            },
            Self::ToggleAlwaysOnTop => KeyCombo {
                key: Key::T,
                ctrl: true,
                alt: false,
                shift: true,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    pub key: Key,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl KeyCombo {
    pub fn matches(self, key: Key, mods: Modifiers) -> bool {
        let ctrl_mod = mods.ctrl || mods.command;
        self.key == key && self.ctrl == ctrl_mod && self.alt == mods.alt && self.shift == mods.shift
    }

    pub fn format(self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(key_to_str(self.key));
        parts.join("+")
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut key = None;
        for part in raw.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" => alt = true,
                "shift" => shift = true,
                other => {
                    if key.is_some() {
                        return None;
                    }
                    key = str_to_key(other);
                }
            }
        }
        Some(Self {
            key: key?,
            ctrl,
            alt,
            shift,
        })
    }

    /// Converts to Win32 `RegisterHotKey` `(fsModifiers, vk)`. Requires at least Ctrl or Alt so
    /// optional global hotkeys never hijack plain typing in other applications.
    pub fn to_win_global_hotkey(self) -> Option<(u32, u32)> {
        if !self.ctrl && !self.alt {
            return None;
        }
        let mut mods = 0x4000u32; // MOD_NOREPEAT
        if self.alt {
            mods |= 0x0001;
        }
        if self.ctrl {
            mods |= 0x0002;
        }
        if self.shift {
            mods |= 0x0004;
        }
        let vk = key_to_win_vk(self.key)?;
        Some((mods, vk))
    }
}

/// FP4.5A: a key press this frame that is NOT an auto-repeat (holding the key
/// down produces repeat events; egui's `key_pressed` includes them).
fn pressed_without_repeat(input: &eframe::egui::InputState, key: Key) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            eframe::egui::Event::Key {
                key: k,
                pressed: true,
                repeat: false,
                ..
            } if *k == key
        )
    })
}

fn key_to_str(key: Key) -> &'static str {
    match key {
        Key::Space => "Space",
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::Home => "Home",
        Key::End => "End",
        Key::Escape => "Esc",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Comma => ",",
        Key::Period => ".",
        Key::A => "A",
        Key::B => "B",
        Key::C => "C",
        Key::D => "D",
        Key::E => "E",
        Key::F => "F",
        Key::G => "G",
        Key::H => "H",
        Key::I => "I",
        Key::J => "J",
        Key::K => "K",
        Key::L => "L",
        Key::M => "M",
        Key::N => "N",
        Key::O => "O",
        Key::P => "P",
        Key::Q => "Q",
        Key::R => "R",
        Key::S => "S",
        Key::T => "T",
        Key::U => "U",
        Key::V => "V",
        Key::W => "W",
        Key::X => "X",
        Key::Y => "Y",
        Key::Z => "Z",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        _ => "Unknown",
    }
}

fn str_to_key(s: &str) -> Option<Key> {
    match s {
        "space" => Some(Key::Space),
        "left" | "arrowleft" => Some(Key::ArrowLeft),
        "right" | "arrowright" => Some(Key::ArrowRight),
        "up" | "arrowup" => Some(Key::ArrowUp),
        "down" | "arrowdown" => Some(Key::ArrowDown),
        "home" => Some(Key::Home),
        "end" => Some(Key::End),
        "esc" | "escape" => Some(Key::Escape),
        "[" | "openbracket" => Some(Key::OpenBracket),
        "]" | "closebracket" => Some(Key::CloseBracket),
        "," | "comma" => Some(Key::Comma),
        "." | "period" => Some(Key::Period),
        "a" => Some(Key::A),
        "b" => Some(Key::B),
        "c" => Some(Key::C),
        "d" => Some(Key::D),
        "e" => Some(Key::E),
        "f" => Some(Key::F),
        "g" => Some(Key::G),
        "h" => Some(Key::H),
        "i" => Some(Key::I),
        "j" => Some(Key::J),
        "k" => Some(Key::K),
        "l" => Some(Key::L),
        "m" => Some(Key::M),
        "n" => Some(Key::N),
        "o" => Some(Key::O),
        "p" => Some(Key::P),
        "q" => Some(Key::Q),
        "r" => Some(Key::R),
        "s" => Some(Key::S),
        "t" => Some(Key::T),
        "u" => Some(Key::U),
        "v" => Some(Key::V),
        "w" => Some(Key::W),
        "x" => Some(Key::X),
        "y" => Some(Key::Y),
        "z" => Some(Key::Z),
        "f1" => Some(Key::F1),
        "f2" => Some(Key::F2),
        "f3" => Some(Key::F3),
        "f4" => Some(Key::F4),
        "f5" => Some(Key::F5),
        "f6" => Some(Key::F6),
        "f7" => Some(Key::F7),
        "f8" => Some(Key::F8),
        "f9" => Some(Key::F9),
        "f10" => Some(Key::F10),
        "f11" => Some(Key::F11),
        "f12" => Some(Key::F12),
        _ => None,
    }
}

fn key_to_win_vk(key: Key) -> Option<u32> {
    Some(match key {
        Key::Space => 0x20,
        Key::ArrowLeft => 0x25,
        Key::ArrowUp => 0x26,
        Key::ArrowRight => 0x27,
        Key::ArrowDown => 0x28,
        Key::Home => 0x24,
        Key::End => 0x23,
        Key::A => b'A' as u32,
        Key::B => b'B' as u32,
        Key::C => b'C' as u32,
        Key::D => b'D' as u32,
        Key::E => b'E' as u32,
        Key::F => b'F' as u32,
        Key::G => b'G' as u32,
        Key::H => b'H' as u32,
        Key::I => b'I' as u32,
        Key::J => b'J' as u32,
        Key::K => b'K' as u32,
        Key::L => b'L' as u32,
        Key::M => b'M' as u32,
        Key::N => b'N' as u32,
        Key::O => b'O' as u32,
        Key::P => b'P' as u32,
        Key::Q => b'Q' as u32,
        Key::R => b'R' as u32,
        Key::S => b'S' as u32,
        Key::T => b'T' as u32,
        Key::U => b'U' as u32,
        Key::V => b'V' as u32,
        Key::W => b'W' as u32,
        Key::X => b'X' as u32,
        Key::Y => b'Y' as u32,
        Key::Z => b'Z' as u32,
        Key::F1 => 0x70,
        Key::F2 => 0x71,
        Key::F3 => 0x72,
        Key::F4 => 0x73,
        Key::F5 => 0x74,
        Key::F6 => 0x75,
        Key::F7 => 0x76,
        Key::F8 => 0x77,
        Key::F9 => 0x78,
        Key::F10 => 0x79,
        Key::F11 => 0x7A,
        Key::F12 => 0x7B,
        _ => return None,
    })
}

pub const REBINDABLE_KEYS: &[Key] = &[
    Key::Space,
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::ArrowUp,
    Key::ArrowDown,
    Key::Home,
    Key::End,
    Key::OpenBracket,
    Key::CloseBracket,
    Key::Comma,
    Key::Period,
    Key::A,
    Key::B,
    Key::C,
    Key::D,
    Key::E,
    Key::F,
    Key::G,
    Key::H,
    Key::I,
    Key::J,
    Key::K,
    Key::L,
    Key::M,
    Key::N,
    Key::O,
    Key::P,
    Key::Q,
    Key::R,
    Key::S,
    Key::T,
    Key::U,
    Key::V,
    Key::W,
    Key::X,
    Key::Y,
    Key::Z,
    Key::F1,
    Key::F2,
    Key::F3,
    Key::F4,
    Key::F5,
    Key::F6,
    Key::F7,
    Key::F8,
    Key::F9,
    Key::F10,
    Key::F11,
    Key::F12,
];

#[derive(Debug, Clone)]
pub struct ShortcutMap {
    bindings: BTreeMap<ShortcutAction, KeyCombo>,
}

impl Default for ShortcutMap {
    fn default() -> Self {
        let bindings = ShortcutAction::ALL
            .into_iter()
            .map(|a| (a, a.default_combo()))
            .collect();
        Self { bindings }
    }
}

impl ShortcutMap {
    pub fn from_overrides(overrides: &BTreeMap<String, String>) -> Self {
        let mut map = Self::default();
        for (id, raw) in overrides {
            if let (Some(act), Some(combo)) = (ShortcutAction::from_id(id), KeyCombo::parse(raw)) {
                map.bindings.insert(act, combo);
            }
        }
        map
    }

    pub fn to_overrides(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (&act, &combo) in &self.bindings {
            if combo != act.default_combo() {
                out.insert(act.id().to_owned(), combo.format());
            }
        }
        out
    }

    pub fn get(&self, action: ShortcutAction) -> KeyCombo {
        self.bindings
            .get(&action)
            .copied()
            .unwrap_or_else(|| action.default_combo())
    }

    pub fn set(&mut self, action: ShortcutAction, combo: KeyCombo) {
        self.bindings.insert(action, combo);
    }

    pub fn reset_defaults(&mut self) {
        *self = Self::default();
    }

    pub fn conflicts(&self) -> Vec<(ShortcutAction, ShortcutAction, String)> {
        let mut by_combo: BTreeMap<String, Vec<ShortcutAction>> = BTreeMap::new();
        for (&act, &combo) in &self.bindings {
            by_combo.entry(combo.format()).or_default().push(act);
        }
        let mut out = Vec::new();
        for (label, list) in by_combo {
            if list.len() > 1 {
                for pair in list.windows(2) {
                    out.push((pair[0], pair[1], label.clone()));
                }
            }
        }
        out
    }

    pub fn match_pressed(&self, input: &eframe::egui::InputState) -> Vec<ShortcutAction> {
        let mut matched = Vec::new();
        let mods = input.modifiers;
        for &act in &ShortcutAction::ALL {
            let combo = self.get(act);
            // FP4.5A: the mini-player toggle must not re-trigger from
            // key-repeat while I is held (egui's `key_pressed` includes
            // auto-repeat); every other action keeps its existing behavior.
            let hit = if act == ShortcutAction::ToggleMiniPlayer {
                pressed_without_repeat(input, combo.key) && combo.matches(combo.key, mods)
            } else {
                input.key_pressed(combo.key) && combo.matches(combo.key, mods)
            };
            // Keep YouTube-standard `K` secondary alias for Play/Pause when Play/Pause uses Space.
            let k_alias = act == ShortcutAction::PlayPause
                && combo.key == Key::Space
                && !combo.ctrl
                && !combo.alt
                && !combo.shift
                && input.key_pressed(Key::K)
                && !mods.ctrl
                && !mods.command
                && !mods.alt
                && !mods.shift;
            if hit || k_alias {
                matched.push(act);
            }
        }
        matched
    }

    /// Global hotkey specs for optional OS-wide playback/PiP triggers (always require Ctrl/Alt).
    pub fn global_hotkey_specs(&self, enabled: bool) -> Vec<GlobalHotkeySpec> {
        if !enabled {
            return Vec::new();
        }
        let defaults = [
            (
                ShortcutAction::TogglePip,
                self.get(ShortcutAction::TogglePip),
            ),
            (
                ShortcutAction::ToggleAudioOnly,
                self.get(ShortcutAction::ToggleAudioOnly),
            ),
            (
                ShortcutAction::ToggleAlwaysOnTop,
                self.get(ShortcutAction::ToggleAlwaysOnTop),
            ),
            (
                ShortcutAction::PlayPause,
                KeyCombo {
                    key: Key::K,
                    ctrl: true,
                    alt: true,
                    shift: false,
                },
            ),
            (
                ShortcutAction::NextQueue,
                KeyCombo {
                    key: Key::N,
                    ctrl: true,
                    alt: true,
                    shift: false,
                },
            ),
            (
                ShortcutAction::PrevQueue,
                KeyCombo {
                    key: Key::P,
                    ctrl: true,
                    alt: true,
                    shift: false,
                },
            ),
        ];
        defaults
            .into_iter()
            .filter_map(|(act, combo)| {
                let (win_mods, win_vk) = combo.to_win_global_hotkey()?;
                Some(GlobalHotkeySpec {
                    action_id: act.id().to_owned(),
                    win_mods,
                    win_vk,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn miniplayer_binding_defaults_to_plain_i_without_key_repeat() {
        let map = ShortcutMap::default();
        let combo = map.get(ShortcutAction::ToggleMiniPlayer);
        // Default binding: plain I (no modifiers), matching the HTML reference.
        assert_eq!(combo.key, Key::I);
        assert!(!combo.ctrl && !combo.alt && !combo.shift);
        // No default conflict: plain I is not bound to any other action.
        assert!(
            ShortcutAction::ALL
                .into_iter()
                .filter(|a| *a != ShortcutAction::ToggleMiniPlayer)
                .all(|a| a.default_combo() != combo)
        );

        // A fresh (non-repeat) press matches, and key-repeat events are
        // filtered for the mini-player toggle so holding I never re-toggles.
        let key_event = |repeat: bool| {
            vec![eframe::egui::Event::Key {
                key: Key::I,
                physical_key: Some(Key::I),
                pressed: true,
                repeat,
                modifiers: Modifiers::NONE,
            }]
        };
        let ctx = eframe::egui::Context::default();
        let run = |events: Vec<eframe::egui::Event>| {
            let raw = eframe::egui::RawInput {
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |_ui| {});
            out.textures_delta.clear();
            ctx.input(|i| {
                let matched = map.match_pressed(i);
                matched.contains(&ShortcutAction::ToggleMiniPlayer)
            })
        };
        assert!(run(key_event(false)), "fresh press must match");
        assert!(!run(key_event(true)), "key-repeat must not re-toggle");
        // Modifier variants of I never trigger the mini-player.
        let with_ctrl = vec![eframe::egui::Event::Key {
            key: Key::I,
            physical_key: Some(Key::I),
            pressed: true,
            repeat: false,
            modifiers: Modifiers {
                ctrl: true,
                ..Default::default()
            },
        }];
        assert!(!run(with_ctrl), "Ctrl+I must not toggle the mini-player");
    }

    #[test]
    fn parses_formats_and_detects_shortcut_conflicts() {
        let combo = KeyCombo::parse("Ctrl+Shift+P").unwrap();
        assert_eq!(combo.format(), "Ctrl+Shift+P");
        assert!(combo.to_win_global_hotkey().is_some());

        let plain = KeyCombo::parse("Space").unwrap();
        // Plain keys without Ctrl/Alt must never be registered globally.
        assert!(plain.to_win_global_hotkey().is_none());

        let mut map = ShortcutMap::default();
        assert!(map.conflicts().is_empty());
        map.set(
            ShortcutAction::ToggleMute,
            ShortcutAction::ToggleFullscreen.default_combo(),
        );
        let conflicts = map.conflicts();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].2, "F");

        let overrides = map.to_overrides();
        let reloaded = ShortcutMap::from_overrides(&overrides);
        assert_eq!(
            reloaded.get(ShortcutAction::ToggleMute),
            ShortcutAction::ToggleFullscreen.default_combo()
        );
        map.reset_defaults();
        assert!(map.conflicts().is_empty());
    }
}
