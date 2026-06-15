use macroquad::prelude::*;

/// Printable ASCII characters we expect the default font to render.
///
/// This intentionally covers:
/// - digits
/// - uppercase/lowercase letters
/// - punctuation
/// - common UI symbols used in labels/prompts
const PRINTABLE_ASCII: &str =
    " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~";

/// Font sizes currently used across:
/// - main menu
/// - lobby HUD
/// - shared settings overlay
/// - match HUD
/// - meeting screen
/// - verdict/endgame screens
///
/// Keeping these centralised reduces surprise font-atlas churn when switching
/// between screens.
const DEFAULT_FONT_SIZES: &[u16] = &[
    12,
    14,
    16,
    18,
    20,
    22,
    24,
    26,
    28,
    30,
    32,
    36,
    38,
    40,
    48,
    50,
    56,
    64,
    72,
];

/// Small runtime helper that re-primes Macroquad's default font glyph cache.
///
/// This is deliberately lightweight:
/// - pre-cache once on startup;
/// - pre-cache again after detected window-size changes;
/// - pre-cache again after app-state transitions when requested by main.rs.
///
/// It does not render anything visible.
pub struct UiTextCache {
    last_width: i32,
    last_height: i32,
    refresh_frames_remaining: u8,
}

impl UiTextCache {
    pub fn new() -> Self {
        let (width, height) = current_screen_size_i32();

        let mut cache = Self {
            last_width: width,
            last_height: height,
            refresh_frames_remaining: 8,
        };

        cache.refresh_now();

        cache
    }

    /// Request a short refresh window.
    ///
    /// Use this around major app-state transitions, for example:
    /// MainMenu -> Lobby, Lobby -> InMatch, InMatch -> Lobby.
    pub fn request_refresh(&mut self) {
        self.refresh_frames_remaining = self.refresh_frames_remaining.max(8);
    }

    /// Call once per frame from main.rs.
    pub fn update(&mut self) {
        let (width, height) = current_screen_size_i32();

        if width != self.last_width || height != self.last_height {
            self.last_width = width;
            self.last_height = height;
            self.refresh_frames_remaining = 12;
        }

        if self.refresh_frames_remaining > 0 {
            self.refresh_now();
            self.refresh_frames_remaining -= 1;
        }
    }

    pub fn refresh_now(&mut self) {
        precache_default_font();
    }
}

fn current_screen_size_i32() -> (i32, i32) {
    (
        screen_width().round() as i32,
        screen_height().round() as i32,
    )
}

/// Prime the default font cache for common UI sizes.
///
/// `measure_text` is intentionally used because it asks Macroquad to resolve
/// glyph metrics without drawing visible text.
pub fn precache_default_font() {
    for &font_size in DEFAULT_FONT_SIZES {
        measure_text(PRINTABLE_ASCII, None, font_size, 1.0);

        // Also measure characters individually. This is a little redundant, but
        // helps avoid relying on any one string-shaping path to touch every glyph.
        for ch in PRINTABLE_ASCII.chars() {
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            measure_text(s, None, font_size, 1.0);
        }
    }
}