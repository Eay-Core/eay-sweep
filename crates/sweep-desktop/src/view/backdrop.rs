//! What is painted behind the pages, and how the panels over it look.

use crate::prefs::{Background, GlassBlur, Preferences};
use eayui_core::{
    DecorationImage, EayTheme, Gradient, ImageFit, ImageId, LiquidGlass, NodeId, Rgba, UiArena, div,
};

/// Where each glow sits, as a share of the area, and its radius as a share of the longer side.
const GLOWS: [([f32; 2], f32); 3] = [
    ([0.05, 0.0], 0.70),
    ([1.0, 0.15], 0.60),
    ([0.65, 1.1], 0.65),
];
/// Fades a glow out along a curve: a straight ramp shows a visible edge.
const FALLOFF: [f32; 5] = [1.0, 0.76, 0.40, 0.12, 0.0];

/// The base colour and the three glows over it. `None` is the plain canvas of the theme.
fn colors(background: Background, dark: bool) -> Option<[u32; 4]> {
    Some(match (background, dark) {
        (Background::Plain, _) => return None,
        (Background::Graphite, true) => [0x0D0F13, 0x232833, 0x1A1E27, 0x171A21],
        (Background::Graphite, false) => [0xEEF0F4, 0xFFFFFF, 0xDDE2EA, 0xE4E8EF],
        (Background::Amber, true) => [0x120D0A, 0x47290F, 0x36180F, 0x2A1D12],
        (Background::Amber, false) => [0xFFF6EA, 0xFFE0B5, 0xFFD2BD, 0xFFEBC4],
        (Background::Ocean, true) => [0x070F1A, 0x0F3558, 0x0B3A48, 0x182A5C],
        (Background::Ocean, false) => [0xEBF5FD, 0xBFE0FA, 0xBDEBEE, 0xCFDCFB],
        (Background::Aurora, true) => [0x07120F, 0x0C4238, 0x24305F, 0x3A2358],
        (Background::Aurora, false) => [0xEEFAF6, 0xBDEFDD, 0xCBD9FC, 0xE4D3FA],
        (Background::Forest, true) => [0x0A110B, 0x1B3D22, 0x2C3A14, 0x10372F],
        (Background::Forest, false) => [0xF2F8EE, 0xCDEBC6, 0xE6EDB9, 0xC2EBDC],
        (Background::Dusk, true) => [0x100B18, 0x3C2060, 0x56203F, 0x1F2A62],
        (Background::Dusk, false) => [0xF7F2FD, 0xDDCDF9, 0xFBCFE0, 0xCFD8FC],
        (Background::Rose, true) => [0x160B0E, 0x56202E, 0x4A2418, 0x3A1D45],
        (Background::Rose, false) => [0xFFF3F3, 0xFFCDD3, 0xFFDCC4, 0xF0D1F3],
    })
}

/// Side of the square of [`grain`], in pixels.
const GRAIN: u32 = 1024;

/// Faint noise. A dark gradient has few steps between its colours, and without it each step
/// shows as a stripe.
fn grain(arena: &mut UiArena) -> DecorationImage {
    let id = ImageId(0x4752_4149);
    arena.images.ensure_with(id, || {
        let mut seed = 0x9E37_79B9_u32;
        let pixels = (0..GRAIN * GRAIN).flat_map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let light = if seed & 1 == 0 { 0 } else { 255 };
            [light, light, light, (seed >> 8) as u8 % 7]
        });
        (GRAIN, GRAIN, pixels.collect())
    });
    DecorationImage::new(id, ImageFit::Cover)
}

/// How much of the desktop shows through the background when the window is glass.
fn see_through(prefs: &Preferences, dark: bool) -> f32 {
    // The most that the brightest text can bear, by the test below. A plain canvas is the darkest.
    let most = match (prefs.glass_blur, dark, prefs.background) {
        (GlassBlur::Vivid, true, Background::Plain) => 0.57,
        (GlassBlur::Vivid, true, _) => 0.42,
        (GlassBlur::Soft, true, _) => 0.60,
        // Text could bear all of it, but then the chosen background would be gone.
        _ => 0.80,
    };
    most * transparency(prefs)
}

fn transparency(prefs: &Preferences) -> f32 {
    f32::from(prefs.glass_transparency.min(100)) / 100.0
}

/// Whether the blurred desktop shows through the window. `crate::blur_desktop` draws it.
pub fn shows_desktop(prefs: &Preferences, arena: &UiArena) -> bool {
    crate::SEE_THROUGH && prefs.glass && !arena.reduced_transparency
}

/// What is behind everything: the background, and with glass the blurred desktop under it.
pub fn window(
    prefs: &Preferences,
    dark: bool,
    size: (f32, f32),
    arena: &mut UiArena,
    t: &EayTheme,
) -> Vec<NodeId> {
    let canvas = t.colors.canvas.with_alpha(1.0);
    let fill = || div().absolute().inset_all(0.0).bg(canvas);
    if !shows_desktop(prefs, arena) {
        let mut out = vec![fill().build(arena)];
        out.extend(layers(prefs.background, dark, size, 0.0, arena));
        return out;
    }
    let mut tint = layers(prefs.background, dark, size, 0.0, arena);
    if tint.is_empty() {
        tint.push(fill().build(arena));
    }
    let tint = div()
        .absolute()
        .inset_all(0.0)
        .opacity(1.0 - see_through(prefs, dark))
        .children(tint)
        .build(arena);
    vec![tint]
}

/// Layers that fill a `w` by `h` area with `background`, bottom first.
pub fn layers(
    background: Background,
    dark: bool,
    (w, h): (f32, f32),
    radius: f32,
    arena: &mut UiArena,
) -> Vec<NodeId> {
    let Some([base, glows @ ..]) = colors(background, dark) else {
        return Vec::new();
    };
    let fill = || {
        div()
            .absolute()
            .inset(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .rounded(radius)
    };
    let mut out = vec![fill().bg(Rgba::hex(base)).build(arena)];
    for (color, (center, reach)) in glows.into_iter().zip(GLOWS) {
        let color = Rgba::hex(color);
        let size = 2.0 * reach * w.max(h);
        out.push(
            div()
                .absolute()
                .inset(
                    Some(center[1] * h - size / 2.0),
                    None,
                    None,
                    Some(center[0] * w - size / 2.0),
                )
                .w(size)
                .h(size)
                .bg_gradient(Gradient::radial_stops(
                    [0.5, 0.5],
                    0.5,
                    &FALLOFF.map(|a| color.with_alpha(a)),
                ))
                .build(arena),
        );
    }
    let mut grain = grain(arena);
    grain.opacity = if dark { 1.0 } else { 0.5 };
    out.push(fill().decoration_image(grain).build(arena));
    out
}

/// The theme for the pages. Dialogs keep the one of the app: they float over text and have to
/// stay solid.
pub fn page_theme(prefs: &Preferences, dark: bool, reduced: bool, t: &EayTheme) -> EayTheme {
    let mut page = *t;
    let c = &mut page.colors;
    c.canvas = c.canvas.with_alpha(1.0);
    if prefs.glass || prefs.background != Background::Plain {
        // The colours behind the text cost contrast.
        c.text_muted = c.text_muted.lerp(c.text_secondary, 0.9);
    }
    if prefs.glass && !reduced {
        // Brighter text can bear more of the desktop.
        c.text_secondary = c.text_secondary.lerp(c.text, transparency(prefs).powi(2));
        c.text_muted = c.text_secondary;
        if !dark {
            // shortcut: dark colours stay as they are, because buttons put white text on them;
            // give text its own colours when warnings get hard to read there.
            for tone in [&mut c.warning, &mut c.danger, &mut c.success] {
                *tone = tone.lerp(c.text, 0.45 * transparency(prefs));
            }
        }
        c.surface = c.surface.with_alpha(if dark { 0.50 } else { 0.55 });
        c.canvas = c.canvas.with_alpha(if dark { 0.35 } else { 0.50 });
        // Close to the solid colours, because components also use them with an alpha of their own.
        c.elevated = c
            .elevated
            .lerp(c.text, if dark { 0.16 } else { 0.03 })
            .with_alpha(0.70);
        c.hover = c.hover.lerp(c.text, 0.06).with_alpha(0.55);
        c.border = c
            .border
            .lerp(c.text, if dark { 0.20 } else { 0.10 })
            .with_alpha(0.65);
    }
    page
}

/// The material of the sidebar and the top bar.
pub fn glass(prefs: &Preferences, dark: bool, t: &EayTheme) -> LiquidGlass {
    let mut glass = LiquidGlass::THICK
        .dark(dark)
        .tinted(t.colors.surface.with_alpha(if dark { 0.35 } else { 0.15 }));
    // The preset is made for small panels: on bars this long its light is too strong.
    let shine = f32::from(prefs.glass_shine.min(100)) / 100.0;
    glass.inner_glow = 0.1 * shine;
    glass.rim = 1.8 * shine;
    glass.rim_width = 1.1;
    glass
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brand_theme;

    fn luminance(c: Rgba) -> f32 {
        let f = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }

    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable_on_every_background() {
        for background in Background::ALL {
            for dark in [true, false] {
                for glass_blur in GlassBlur::ALL {
                    for glass_transparency in (0..=100).step_by(5) {
                        let prefs = Preferences {
                            background,
                            glass: true,
                            glass_blur,
                            glass_transparency,
                            ..Preferences::default()
                        };
                        let worst = worst_contrast(&prefs, dark);
                        assert!(worst >= 4.5, "{prefs:?} dark={dark}: {worst:.2}");
                    }
                }
            }
        }
    }

    fn worst_contrast(prefs: &Preferences, dark: bool) -> f32 {
        let c = page_theme(prefs, dark, false, &brand_theme(dark)).colors;
        let own = colors(prefs.background, dark).map_or(vec![c.canvas.with_alpha(1.0)], |all| {
            all.into_iter().map(Rgba::hex).collect()
        });
        // The blur over a black and over a white desktop, measured on macOS 27. Strong colours
        // come out between the two.
        let desktop = match (prefs.glass_blur, dark) {
            (GlassBlur::Vivid, true) => [0x222222, 0xB5B5B5],
            (GlassBlur::Vivid, false) => [0x898989, 0xF3F3F3],
            (GlassBlur::Soft, true) => [0x2C2C2C, 0x919191],
            (GlassBlur::Soft, false) => [0xA3A3A3, 0xEFEFEF],
            (GlassBlur::Frosted, true) => [0x363636, 0x696969],
            (GlassBlur::Frosted, false) => [0xD4D4D4, 0xE9E9E9],
        };
        let share = see_through(prefs, dark);
        let mut worst = f32::MAX;
        for bg in own {
            for behind in [bg, Rgba::hex(desktop[0]), Rgba::hex(desktop[1])] {
                let bg = bg.lerp(behind, share);
                for on in [bg, bg.lerp(c.surface.with_alpha(1.0), c.surface.a)] {
                    for text in [c.text, c.text_secondary, c.text_muted] {
                        worst = worst.min(contrast(text, on));
                    }
                    if !dark {
                        for tone in [c.warning, c.danger, c.success] {
                            // Used for titles and numbers, which need 3 instead of 4.5.
                            worst = worst.min(contrast(tone, on) * 1.5);
                        }
                    }
                }
            }
        }
        worst
    }
}
