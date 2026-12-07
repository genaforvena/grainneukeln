//! The visual identity of the TUI: the palette, the `grain` theme's role table and the gradient helpers the
//! banner uses. Port of `tui/theme.py` (Python `grain_theme` and `gradient`). Functional parity, not pixel
//! parity (owner decision #185): the roles are the ones `tui/app.tcss` reads, so a re-tint is one edit here.
//! Plain std types, no dependencies; the renderer turns an `Rgb` into its own colour type.

/// An sRGB colour. Hex strings are `#rrggbb`, as in the Python source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// Palette, one source of truth (Python `BG`, `SURFACE`, ... constants).
pub const BG: Rgb = Rgb(0x15, 0x16, 0x1e); // screen
pub const SURFACE: Rgb = Rgb(0x1a, 0x1b, 0x26); // inputs / logs
pub const PANEL: Rgb = Rgb(0x24, 0x28, 0x3b); // raised chrome (table header, footer)
pub const FG: Rgb = Rgb(0xc0, 0xca, 0xf5); // body text
pub const DIM: Rgb = Rgb(0x56, 0x5f, 0x89); // helper / captions

pub const VIOLET: Rgb = Rgb(0xbb, 0x9a, 0xf7);
pub const CYAN: Rgb = Rgb(0x7d, 0xcf, 0xff);
pub const BLUE: Rgb = Rgb(0x7a, 0xa2, 0xf7);
pub const TEAL: Rgb = Rgb(0x73, 0xda, 0xca);
pub const AMBER: Rgb = Rgb(0xff, 0x9e, 0x64);
pub const GREEN: Rgb = Rgb(0x9e, 0xce, 0x6a);
pub const YELLOW: Rgb = Rgb(0xe0, 0xaf, 0x68);
pub const RED: Rgb = Rgb(0xf7, 0x76, 0x8e);

/// The base roles of the `grain` theme (Python `Theme(primary=..., ...)`), by Textual's variable name.
pub const GRAIN_ROLES: &[(&str, Rgb)] = &[
    ("primary", VIOLET),
    ("secondary", CYAN),
    ("accent", AMBER),
    ("foreground", FG),
    ("background", BG),
    ("surface", SURFACE),
    ("panel", PANEL),
    ("success", GREEN),
    ("warning", YELLOW),
    ("error", RED),
];

/// A value of the theme's extra variables (Python `variables={...}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarValue {
    Color(Rgb),
    /// A colour with an alpha, Textual's `"{colour} 35%"` string.
    Alpha(Rgb, u8),
    Text(&'static str),
}

/// The theme's extra variables, in the order of `tui/theme.py`.
pub const GRAIN_VARIABLES: &[(&str, VarValue)] = &[
    ("block-cursor-foreground", VarValue::Color(BG)),
    ("block-cursor-background", VarValue::Color(VIOLET)),
    ("block-cursor-text-style", VarValue::Text("bold")),
    ("input-cursor-background", VarValue::Color(CYAN)),
    ("input-selection-background", VarValue::Alpha(VIOLET, 35)),
    ("footer-key-foreground", VarValue::Color(CYAN)),
    ("footer-description-foreground", VarValue::Color(FG)),
    ("scrollbar", VarValue::Color(PANEL)),
    ("scrollbar-hover", VarValue::Color(VIOLET)),
    ("scrollbar-active", VarValue::Color(CYAN)),
    ("border", VarValue::Color(VIOLET)),
];

/// The theme is dark (Python `dark=True`).
pub const GRAIN_DARK: bool = true;

/// Python `round()`: halves go to the even neighbour (`round(0.5) == 0`, `round(2.5) == 2`).
fn round_half_even(x: f64) -> f64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        r - x.signum()
    } else {
        r
    }
}

/// Python `_hex`: each channel is `int(round(c))` clamped to 0..=255.
pub fn hex_of(c: [f64; 3]) -> String {
    let ch = |v: f64| round_half_even(v).clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", ch(c[0]), ch(c[1]), ch(c[2]))
}

/// Python `_rgb`: `#rrggbb` to three channels. The leading `#` is optional, as in the source.
pub fn parse_hex(h: &str) -> Option<Rgb> {
    let h = h.trim_start_matches('#');
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some(Rgb(byte(0)?, byte(2)?, byte(4)?))
}

/// Python `gradient(n, stops)`: `n` hex colours spread evenly across `stops` (hex strings).
/// Returns an empty list for `n == 0`; a single stop, or `n == 1`, repeats the first stop.
pub fn gradient(n: usize, stops: &[&str]) -> Vec<String> {
    let cols: Vec<[f64; 3]> = stops
        .iter()
        .map(|s| parse_hex(s).expect("gradient stops are #rrggbb").into_f64())
        .collect();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 || cols.len() == 1 {
        return vec![hex_of(cols[0]); n];
    }
    let segs = cols.len() - 1;
    (0..n)
        .map(|i| {
            let p = i as f64 / (n - 1) as f64 * segs as f64;
            let j = (p as usize).min(segs - 1);
            let f = p - j as f64;
            let (a, b) = (cols[j], cols[j + 1]);
            hex_of([
                a[0] + (b[0] - a[0]) * f,
                a[1] + (b[1] - a[1]) * f,
                a[2] + (b[2] - a[2]) * f,
            ])
        })
        .collect()
}

impl Rgb {
    fn into_f64(self) -> [f64; 3] {
        [self.0 as f64, self.1 as f64, self.2 as f64]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_matches_the_python_source() {
        // tui/theme.py, the literal palette values.
        assert_eq!(BG, Rgb(0x15, 0x16, 0x1e));
        assert_eq!(VIOLET, Rgb(0xbb, 0x9a, 0xf7));
        assert_eq!(RED, Rgb(0xf7, 0x76, 0x8e));
        assert_eq!(
            GRAIN_ROLES.iter().find(|r| r.0 == "primary").unwrap().1,
            VIOLET
        );
        assert_eq!(GRAIN_ROLES.iter().find(|r| r.0 == "error").unwrap().1, RED);
    }

    #[test]
    fn every_base_role_app_tcss_reads_is_in_the_table() {
        // The base names `tui/app.tcss` reads as `$name`. `text-muted` and `text-disabled` are not
        // grain roles: Textual derives them, as it derives the `-lighten-N` and `-darken-N` variants.
        let read_by_tcss = [
            "accent",
            "background",
            "error",
            "foreground",
            "panel",
            "primary",
            "secondary",
            "success",
            "surface",
            "warning",
        ];
        for role in read_by_tcss {
            assert!(
                GRAIN_ROLES.iter().any(|r| r.0 == role),
                "app.tcss reads ${role}, not in the grain role table"
            );
        }
        assert_eq!(GRAIN_VARIABLES.len(), 11);
    }

    #[test]
    fn python_round_is_half_even() {
        assert_eq!(round_half_even(0.5), 0.0);
        assert_eq!(round_half_even(1.5), 2.0);
        assert_eq!(round_half_even(2.5), 2.0);
        assert_eq!(round_half_even(-0.5), 0.0);
        assert_eq!(round_half_even(127.4), 127.0);
    }

    #[test]
    fn gradient_matches_the_python_helper() {
        assert!(gradient(0, &["#000000", "#ffffff"]).is_empty());
        assert_eq!(gradient(1, &["#15161e", "#bb9af7"]), vec!["#15161e"]);
        assert_eq!(
            gradient(3, &["#000000", "#ffffff"]),
            vec!["#000000", "#808080", "#ffffff"]
        );
        assert_eq!(gradient(2, &["#7dcfff"]), vec!["#7dcfff", "#7dcfff"]);
        let g = gradient(5, &["#7aa2f7", "#bb9af7", "#ff9e64"]);
        assert_eq!(g.len(), 5);
        assert_eq!(g[0], "#7aa2f7");
        assert_eq!(g[2], "#bb9af7");
        assert_eq!(g[4], "#ff9e64");
    }

    #[test]
    fn parse_hex_rejects_bad_input() {
        assert_eq!(parse_hex("#7dcfff"), Some(CYAN));
        assert_eq!(parse_hex("7dcfff"), Some(CYAN));
        assert_eq!(parse_hex("#7dcf"), None);
        assert_eq!(parse_hex("#zzzzzz"), None);
    }
}
