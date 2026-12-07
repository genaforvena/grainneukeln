//! Oracle check for row 66 (Theme). The expected values are read from `tui/theme.py` by running it with
//! Python (`grain_theme` attributes, `gradient(...)` output), not from the Rust source. Run:
//! `cargo test -p gk-tui --test theme_oracle`.

use gk_tui::theme::{gradient, VarValue, GRAIN_DARK, GRAIN_ROLES, GRAIN_VARIABLES};

fn is_dark() -> bool {
    GRAIN_DARK
}

fn role(name: &str) -> String {
    let (_, c) = GRAIN_ROLES
        .iter()
        .find(|r| r.0 == name)
        .expect("role present");
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

#[test]
fn grain_roles_equal_python_grain_theme() {
    assert!(is_dark(), "Python dark=True");
    let expected = [
        ("primary", "#bb9af7"),
        ("secondary", "#7dcfff"),
        ("accent", "#ff9e64"),
        ("foreground", "#c0caf5"),
        ("background", "#15161e"),
        ("surface", "#1a1b26"),
        ("panel", "#24283b"),
        ("success", "#9ece6a"),
        ("warning", "#e0af68"),
        ("error", "#f7768e"),
    ];
    for (name, hex) in expected {
        assert_eq!(role(name), hex, "role {name}");
    }
    assert_eq!(GRAIN_ROLES.len(), expected.len());
}

#[test]
fn grain_variables_equal_python_variables() {
    let expected: [(&str, &str); 11] = [
        ("block-cursor-foreground", "#15161e"),
        ("block-cursor-background", "#bb9af7"),
        ("block-cursor-text-style", "bold"),
        ("input-cursor-background", "#7dcfff"),
        ("input-selection-background", "#bb9af7 35%"),
        ("footer-key-foreground", "#7dcfff"),
        ("footer-description-foreground", "#c0caf5"),
        ("scrollbar", "#24283b"),
        ("scrollbar-hover", "#bb9af7"),
        ("scrollbar-active", "#7dcfff"),
        ("border", "#bb9af7"),
    ];
    assert_eq!(GRAIN_VARIABLES.len(), expected.len());
    for ((name, value), (ename, evalue)) in GRAIN_VARIABLES.iter().zip(expected) {
        assert_eq!(*name, ename);
        let got = match value {
            VarValue::Color(c) => format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2),
            VarValue::Alpha(c, a) => format!("#{:02x}{:02x}{:02x} {a}%", c.0, c.1, c.2),
            VarValue::Text(t) => t.to_string(),
        };
        assert_eq!(got, evalue, "variable {name}");
    }
}

#[test]
fn gradient_equals_python_gradient() {
    assert_eq!(
        gradient(5, &["#7aa2f7", "#bb9af7", "#ff9e64"]),
        vec!["#7aa2f7", "#9a9ef7", "#bb9af7", "#dd9cae", "#ff9e64"]
    );
    assert_eq!(
        gradient(3, &["#000000", "#ffffff"]),
        vec!["#000000", "#808080", "#ffffff"]
    );
    assert_eq!(gradient(2, &["#7dcfff"]), vec!["#7dcfff", "#7dcfff"]);
    assert_eq!(gradient(1, &["#15161e", "#bb9af7"]), vec!["#15161e"]);
    assert!(gradient(0, &["#000000", "#ffffff"]).is_empty());
}
