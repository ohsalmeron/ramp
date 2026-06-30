use eframe::egui::{Color32, CornerRadius, FontFamily, Stroke, Vec2};
use serde::Deserialize;
use std::collections::HashMap;

// ── OpenCode theme schema ────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct ThemeFile {
    #[serde(default)]
    pub name: String,
    pub dark: ThemeVariant,
}

#[derive(Deserialize)]
pub struct ThemeVariant {
    pub palette: Palette,
    #[serde(default)]
    pub overrides: HashMap<String, String>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
pub struct Palette {
    pub neutral: String,
    pub ink: String,
    pub accent: String,
    pub success: String,
    pub error: String,
    #[serde(default)]
    pub primary: String,
    #[serde(default)]
    pub warning: String,
    #[serde(default)]
    pub info: String,
}

// ── Runtime theme ────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct Theme {
    pub name: String,
    pub bg: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub playing: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub success: Color32,
    pub error: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub border_playing: Color32,
}

impl Theme {
    fn from_variant(name: &str, v: &ThemeVariant) -> Self {
        let bg = hex(&v.palette.neutral);
        let tx = hex(&v.palette.ink);
        let ac = hex(&v.palette.accent);
        let sc = hex(&v.palette.success);
        let er = hex(&v.palette.error);

        let muted = v
            .overrides
            .get("text-weak")
            .map(|s| hex(s))
            .unwrap_or_else(|| blend(bg, tx, 0.5));

        Theme {
            name: name.to_string(),
            bg: rgb(bg),
            panel: rgb(blend(bg, tx, 0.03)),
            card: rgb(blend(bg, tx, 0.06)),
            playing: rgb(blend(bg, ac, 0.08)),
            accent: rgb(ac),
            accent_hover: rgb(lighten(ac, 0.15)),
            success: rgb(sc),
            error: rgb(er),
            text: rgb(tx),
            muted: rgb(muted),
            border: rgb(blend(bg, tx, 0.10)),
            border_playing: rgb(blend(bg, ac, 0.20)),
        }
    }
}



// ── Theme loading ────────────────────────────────────────────────────────

pub fn load_themes() -> Vec<Theme> {
    let mut themes = Vec::new();

    // built-in themes from themes/ directory
    if let Ok(entries) = std::fs::read_dir(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("themes"),
    ) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("json") {
                if let Ok(json) = std::fs::read_to_string(&p) {
                    if let Ok(tf) = serde_json::from_str::<ThemeFile>(&json) {
                        themes.push(Theme::from_variant(&tf.name, &tf.dark));
                    }
                }
            }
        }
    }

    // user themes from ~/.config/ramp/themes/
    if let Some(dir) = dirs::config_dir() {
        let td = dir.join("ramp").join("themes");
        if td.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&td) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.extension().and_then(|x| x.to_str()) == Some("json") {
                        if let Ok(json) = std::fs::read_to_string(&p) {
                            if let Ok(tf) = serde_json::from_str::<ThemeFile>(&json) {
                                themes.push(Theme::from_variant(&tf.name, &tf.dark));
                            }
                        }
                    }
                }
            }
        }
    }

    themes
}

// ── Theme application ────────────────────────────────────────────────────

pub fn apply(ctx: &eframe::egui::Context, t: &Theme) {
    let mut style = (*ctx.global_style()).clone();
    let vis = &mut style.visuals;

    vis.dark_mode = true;
    vis.panel_fill = t.panel;
    vis.window_fill = t.bg;
    vis.faint_bg_color = t.panel;

    let r = CornerRadius::same(6);
    let w = &mut vis.widgets;
    w.noninteractive.bg_fill = t.panel;
    w.noninteractive.weak_bg_fill = t.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    w.noninteractive.corner_radius = r;
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.muted);

    w.inactive.bg_fill = t.card;
    w.inactive.weak_bg_fill = t.card;
    w.inactive.bg_stroke = Stroke::new(1.0, t.border);
    w.inactive.corner_radius = r;
    w.inactive.fg_stroke = Stroke::new(1.0, t.text);

    w.hovered.bg_fill = t.accent_hover;
    w.hovered.weak_bg_fill = t.accent_hover;
    w.hovered.bg_stroke = Stroke::new(1.0, t.border_playing);
    w.hovered.corner_radius = r;

    w.active.bg_fill = t.accent;
    w.active.weak_bg_fill = t.accent;
    w.active.bg_stroke = Stroke::new(1.5, t.accent_hover);
    w.active.corner_radius = r;

    style.spacing.item_spacing = Vec2::new(8.0, 5.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    ctx.set_global_style(style);
    ctx.request_repaint();
}

// ── Fonts ────────────────────────────────────────────────────────────────

pub fn bold_font() -> FontFamily {
    FontFamily::Name(std::sync::Arc::from("WorkSansBlack"))
}

pub fn setup_fonts(ctx: &eframe::egui::Context) {
    let mut fonts = eframe::egui::FontDefinitions::default();

    fonts.font_data.insert(
        "WorkSansRegular".into(),
        std::sync::Arc::new(eframe::egui::FontData::from_static(
            include_bytes!("../fonts/WorkSans-Regular.ttf"),
        )),
    );
    fonts.font_data.insert(
        "WorkSansBlack".into(),
        std::sync::Arc::new(eframe::egui::FontData::from_static(
            include_bytes!("../fonts/WorkSans-Black.ttf"),
        )),
    );
    fonts.font_data.insert(
        "DroidFallback".into(),
        std::sync::Arc::new(eframe::egui::FontData::from_static(
            include_bytes!("../fonts/DroidSansFallbackFull.ttf"),
        )),
    );

    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "WorkSansRegular".into());
    fonts.families.entry(FontFamily::Proportional).or_default().push("DroidFallback".into());
    fonts.families.entry(bold_font()).or_default().push("WorkSansBlack".into());

    ctx.set_fonts(fonts);
}

// ── Color math ────────────────────────────────────────────────────────────

fn hex(s: &str) -> [u8; 3] {
    let mut s = s.trim_start_matches('#');
    // strip alpha channel (#RRGGBBAA → #RRGGBB)
    if s.len() > 6 { s = &s[..6]; }
    // expand shorthand (#RGB → #RRGGBB)
    if s.len() == 3 {
        let b = s.as_bytes();
        return [
            parse_hex_nibble(b[0]) * 17,
            parse_hex_nibble(b[1]) * 17,
            parse_hex_nibble(b[2]) * 17,
        ];
    }
    [
        u8::from_str_radix(&s[0..2], 16).unwrap_or(0),
        u8::from_str_radix(&s[2..4], 16).unwrap_or(0),
        u8::from_str_radix(&s[4..6], 16).unwrap_or(0),
    ]
}

fn parse_hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn blend(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8,
    ]
}

fn lighten(c: [u8; 3], t: f32) -> [u8; 3] {
    blend(c, [255, 255, 255], t)
}
