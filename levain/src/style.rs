//! Tailwind-style class strings mapped onto GPUI's `Styled` API.
//!
//! Only utilities GPUI can honour are supported; anything else is reported
//! once per class through [`unknown`] and otherwise ignored. Spacing follows
//! Tailwind's scale (1 = 4px), and colours are theme tokens (`bg-primary`),
//! `white`, `black`, `transparent` or arbitrary hex (`bg-[#2563eb]`).

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use tauri_plugin_gpui::gpui::{FontWeight, Hsla, Rgba, Styled, px, relative, rgb};

/// The platform's own monospace and UI fonts: GPUI panics on a family it
/// cannot resolve, and on Android tauri-plugin-gpui loads only Roboto, Droid
/// Sans Mono, Cutive Mono and emoji.
pub const MONO: &str = if cfg!(target_os = "android") {
    "Droid Sans Mono"
} else if cfg!(any(target_os = "macos", target_os = "ios")) {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};
pub const SANS: &str = if cfg!(target_os = "android") {
    "Roboto"
} else if cfg!(any(target_os = "macos", target_os = "ios")) {
    "Helvetica Neue"
} else if cfg!(target_os = "windows") {
    "Segoe UI"
} else {
    "DejaVu Sans"
};

/// Theme tokens sent by the app, by name.
pub type Theme = HashMap<String, String>;

/// The state variants a class can be scoped to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Base,
    Hover,
    Active,
    Disabled,
}

/// Splits `classes` into the utilities for `variant`, with the prefix removed.
pub fn for_variant(classes: &str, variant: Variant) -> impl Iterator<Item = &str> {
    classes.split_whitespace().filter_map(move |class| {
        let (prefix, rest) = match class.split_once(':') {
            Some((prefix, rest)) => (Some(prefix), rest),
            None => (None, class),
        };
        matches!(
            (prefix, variant),
            (None, Variant::Base)
                | (Some("hover"), Variant::Hover)
                | (Some("active"), Variant::Active)
                | (Some("disabled"), Variant::Disabled)
        )
        .then_some(rest)
    })
}

pub fn apply<S: Styled>(
    mut style: S,
    utilities: impl Iterator<Item = impl AsRef<str>>,
    theme: &Theme,
) -> S {
    for utility in utilities {
        style = apply_one(style, utility.as_ref(), theme);
    }
    style
}

fn apply_one<S: Styled>(s: S, class: &str, theme: &Theme) -> S {
    match class {
        "flex" => s.flex(),
        "flex-row" => s.flex().flex_row(),
        "flex-col" => s.flex().flex_col(),
        "flex-wrap" => s.flex_wrap(),
        "flex-1" => s.flex_1(),
        "min-w-0" => s.min_w(px(0.)),
        "items-stretch" => s.items_stretch(),
        "text-right" => s.text_right(),
        "text-center" => s.text_center(),
        "font-mono" => s.font_family(MONO),
        "font-sans" => s.font_family(SANS),
        // GPUI antialiases and draws solid borders anyway; transitions are
        // `animate-*` attributes here.
        "antialiased"
        | "subpixel-antialiased"
        | "border-solid"
        | "transition"
        | "transition-all"
        | "transition-colors"
        | "transition-opacity"
        | "transition-transform" => s,
        "border-2" => s.border_2(),
        "border-l-2" => s.border_l_2(),
        "border-l-4" => s.border_l_4(),
        "border-t" => s.border_t_1(),
        "border-b" => s.border_b_1(),
        "border-l" => s.border_l_1(),
        "border-r" => s.border_r_1(),
        "border-x" => s.border_x_1(),
        "border-y" => s.border_y_1(),
        "grow" => s.flex_grow_1(),
        "shrink-0" => s.flex_shrink_0(),
        "items-start" => s.items_start(),
        "items-center" => s.items_center(),
        "items-end" => s.items_end(),
        "justify-start" => s.justify_start(),
        "justify-center" => s.justify_center(),
        "justify-end" => s.justify_end(),
        "justify-between" => s.justify_between(),
        "size-full" => s.size_full(),
        "relative" => s.relative(),
        "absolute" => s.absolute(),
        "w-full" => s.w_full(),
        "h-full" => s.h_full(),
        "overflow-hidden" => s.overflow_hidden(),
        // Scrolling needs the element's id, so the view applies these.
        "overflow-scroll" | "overflow-auto" | "overflow-x-scroll" | "overflow-x-auto"
        | "overflow-y-scroll" | "overflow-y-auto" => s,
        "border" => s.border_1(),
        "rounded" => s.rounded(px(4.)),
        "rounded-sm" => s.rounded(px(2.)),
        "rounded-md" => s.rounded(px(6.)),
        "rounded-lg" => s.rounded(px(8.)),
        "rounded-xl" => s.rounded(px(12.)),
        "rounded-full" => s.rounded_full(),
        "shadow-sm" => s.shadow_sm(),
        "shadow" | "shadow-md" => s.shadow_md(),
        "shadow-lg" => s.shadow_lg(),
        "text-xs" => s.text_xs(),
        "text-sm" => s.text_sm(),
        "text-base" => s.text_base(),
        "text-lg" => s.text_lg(),
        "text-xl" => s.text_xl(),
        "text-2xl" => s.text_2xl(),
        "text-3xl" => s.text_3xl(),
        "font-normal" => s.font_weight(FontWeight::NORMAL),
        "font-medium" => s.font_weight(FontWeight::MEDIUM),
        "font-semibold" => s.font_weight(FontWeight::SEMIBOLD),
        "font-bold" => s.font_weight(FontWeight::BOLD),
        "cursor-pointer" => s.cursor_pointer(),
        "cursor-default" => s.cursor_default(),
        "hidden" => s.hidden(),
        "block" => s.block(),
        _ => apply_parametric(s, class, theme),
    }
}

fn apply_parametric<S: Styled>(s: S, class: &str, theme: &Theme) -> S {
    if let Some(n) = class
        .strip_prefix("opacity-")
        .and_then(|n| n.parse::<f32>().ok())
    {
        return s.opacity(n / 100.);
    }
    let s = match grid(s, class) {
        Ok(s) => return s,
        Err(s) => s,
    };
    if class.starts_with("duration-") || class.starts_with("ease-") {
        return s;
    }
    if let Some(width) = class.strip_prefix("max-w-").and_then(named_width) {
        return s.max_w(px(width));
    }
    if let Some(rest) = class.strip_prefix("leading-") {
        let ratio = match rest {
            "none" => Some(1.),
            "tight" => Some(1.25),
            "snug" => Some(1.375),
            "normal" => Some(1.5),
            "relaxed" => Some(1.625),
            "loose" => Some(2.),
            _ => None,
        };
        if let Some(ratio) = ratio {
            return s.line_height(relative(ratio));
        }
        if let Some(len) = spacing(rest) {
            return s.line_height(px(len));
        }
    }
    // `text-[0.9em]`, `text-[1.25rem]`, `text-[14px]`: an em is taken as a rem.
    if let Some(size) = class
        .strip_prefix("text-[")
        .and_then(|v| v.strip_suffix(']'))
    {
        if let Some(n) = size
            .strip_suffix("rem")
            .or_else(|| size.strip_suffix("em"))
            .and_then(|n| n.parse::<f32>().ok())
        {
            return s.text_size(tauri_plugin_gpui::gpui::rems(n));
        }
        if let Some(n) = size.strip_suffix("px").and_then(|n| n.parse::<f32>().ok()) {
            return s.text_size(px(n));
        }
    }
    // Percentages of the parent: `w-[40%]`, `h-[75%]`.
    for (name, horizontal) in [("w-[", true), ("h-[", false)] {
        if let Some(fraction) = class
            .strip_prefix(name)
            .and_then(|rest| rest.strip_suffix("%]"))
            .and_then(|n| n.parse::<f32>().ok())
        {
            let len = relative(fraction / 100.);
            return if horizontal { s.w(len) } else { s.h(len) };
        }
    }
    const SPACING: &[&str] = &[
        "max-w", "max-h", "min-h", "min-w", "size", "gap", "px", "py", "pt", "pb", "pl", "pr",
        "mx", "my", "mt", "mb", "p", "m", "w", "h", "left", "top", "right", "bottom",
    ];
    for name in SPACING {
        if let Some(len) = class
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix('-'))
            .and_then(spacing)
        {
            let len = px(len);
            return match *name {
                "p" => s.p(len),
                "px" => s.px(len),
                "py" => s.py(len),
                "pt" => s.pt(len),
                "pb" => s.pb(len),
                "pl" => s.pl(len),
                "pr" => s.pr(len),
                "m" => s.m(len),
                "mx" => s.mx(len),
                "my" => s.my(len),
                "mt" => s.mt(len),
                "mb" => s.mb(len),
                "gap" => s.gap(len),
                "w" => s.w(len),
                "h" => s.h(len),
                "size" => s.size(len),
                "max-w" => s.max_w(len),
                "max-h" => s.max_h(len),
                "min-h" => s.min_h(len),
                "left" => s.left(len),
                "top" => s.top(len),
                "right" => s.right(len),
                "bottom" => s.bottom(len),
                _ => s.min_w(len),
            };
        }
    }
    for name in ["bg", "text", "border"] {
        if let Some(color) = class
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix('-'))
            .and_then(|value| color(value, theme))
        {
            return match name {
                "bg" => s.bg(color),
                "text" => s.text_color(color),
                _ => s.border_color(color),
            };
        }
    }
    generated(s, class)
}

/// Grid templates and placement with a number: `grid-cols-3`, `col-span-2`,
/// `row-start-1`. Any other class is given back as `Err`.
fn grid<S: Styled>(s: S, class: &str) -> Result<S, S> {
    let Some((name, n)) = class.rsplit_once('-') else {
        return Err(s);
    };
    let Ok(n) = n.parse::<u16>() else {
        return Err(s);
    };
    let line = || i16::try_from(n).unwrap_or(i16::MAX);
    Ok(match name {
        "grid-cols" => s.grid_cols(n),
        "grid-rows" => s.grid_rows(n),
        "col-span" => s.col_span(n),
        "row-span" => s.row_span(n),
        "col-start" => s.col_start(line()),
        "col-end" => s.col_end(line()),
        "row-start" => s.row_start(line()),
        "row-end" => s.row_end(line()),
        _ => return Err(s),
    })
}

/// A class named for one of `Styled`'s methods (`style_gen.rs`).
fn generated<S: Styled>(mut s: S, class: &str) -> S {
    match crate::style_gen::refinement(class) {
        Some(refinement) => {
            tauri_plugin_gpui::gpui::Refineable::refine(s.style(), &refinement);
            s
        }
        None => unknown(s, class),
    }
}

/// Tailwind's named container widths (`max-w-3xl`) in pixels.
fn named_width(name: &str) -> Option<f32> {
    let rem = match name {
        "3xs" => 16.,
        "2xs" => 18.,
        "xs" => 20.,
        "sm" => 24.,
        "md" => 28.,
        "lg" => 32.,
        "xl" => 36.,
        "2xl" => 42.,
        "3xl" => 48.,
        "4xl" => 56.,
        "5xl" => 64.,
        "6xl" => 72.,
        "7xl" => 80.,
        _ => return None,
    };
    Some(rem * 16.)
}

/// Tailwind's spacing scale in pixels: `4` is 16px, `px` is 1px, and
/// `[13px]` is exactly that.
fn spacing(value: &str) -> Option<f32> {
    if let Some(pixels) = value.strip_prefix('[').and_then(|v| v.strip_suffix("px]")) {
        return pixels.parse().ok();
    }
    match value {
        "px" => Some(1.),
        _ => value.parse::<f32>().ok().map(|n| n * 4.),
    }
}

pub fn color(value: &str, theme: &Theme) -> Option<Hsla> {
    // `/50` is a percentage; `/[.06]` a fraction.
    let (value, alpha) = match value.rsplit_once('/') {
        Some((value, alpha)) => match alpha.strip_prefix('[').and_then(|a| a.strip_suffix(']')) {
            Some(fraction) => (value, fraction.parse::<f32>().ok()?),
            None => (value, alpha.parse::<f32>().ok()? / 100.),
        },
        None => (value, 1.),
    };
    let rgba = match value {
        "white" => rgb(0xffffff),
        "black" => rgb(0x000000),
        "transparent" => Rgba {
            r: 0.,
            g: 0.,
            b: 0.,
            a: 0.,
        },
        _ => match value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            Some(hex) => hex_color(hex)?,
            // A theme token, else Tailwind's palette.
            None => match theme.get(value) {
                Some(hex) => hex_color(hex)?,
                None => rgb(crate::palette::tailwind(value)?),
            },
        },
    };
    Some(Hsla::from(rgba).opacity(alpha))
}

fn hex_color(hex: &str) -> Option<Rgba> {
    let digits = hex.strip_prefix('#')?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(rgb(value)),
        8 => Some(Rgba {
            r: ((value >> 24) & 0xff) as f32 / 255.,
            g: ((value >> 16) & 0xff) as f32 / 255.,
            b: ((value >> 8) & 0xff) as f32 / 255.,
            a: (value & 0xff) as f32 / 255.,
        }),
        _ => None,
    }
}

/// The unsupported classes reported so far.
static REPORTED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

#[cfg(test)]
fn reported(class: &str) -> bool {
    REPORTED
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|r| r.contains(class))
}

fn unknown<S>(s: S, class: &str) -> S {
    let mut reported = REPORTED.lock().unwrap();
    if reported.get_or_insert_default().insert(class.to_owned()) {
        crate::log_line(&format!("levain: unsupported class `{class}`"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_split_by_prefix() {
        let classes = "px-4 hover:opacity-90 active:bg-primary disabled:opacity-50 focus:ring";
        assert_eq!(
            for_variant(classes, Variant::Base).collect::<Vec<_>>(),
            ["px-4"]
        );
        assert_eq!(
            for_variant(classes, Variant::Hover).collect::<Vec<_>>(),
            ["opacity-90"]
        );
        assert_eq!(
            for_variant(classes, Variant::Active).collect::<Vec<_>>(),
            ["bg-primary"]
        );
        assert_eq!(
            for_variant(classes, Variant::Disabled).collect::<Vec<_>>(),
            ["opacity-50"]
        );
    }

    #[test]
    fn colors_resolve_tokens_hex_and_alpha() {
        let theme = Theme::from([("primary".into(), "#2563eb".into())]);
        assert_eq!(color("primary", &theme), Some(Hsla::from(rgb(0x2563eb))));
        assert_eq!(color("[#ff0000]", &theme), Some(Hsla::from(rgb(0xff0000))));
        assert_eq!(color("white/50", &theme).map(|c| c.a), Some(0.5));
        assert_eq!(color("missing", &theme), None);
    }

    #[test]
    fn scroll_classes_are_supported() {
        // The view makes these elements scroll (it needs their id); styling
        // must not report them.
        for class in [
            "overflow-scroll",
            "overflow-auto",
            "overflow-x-scroll",
            "overflow-x-auto",
            "overflow-y-scroll",
            "overflow-y-auto",
        ] {
            apply(
                tauri_plugin_gpui::gpui::div(),
                [class].into_iter(),
                &Theme::new(),
            );
            assert!(!reported(class), "{class} reported as unsupported");
        }
        apply(
            tauri_plugin_gpui::gpui::div(),
            ["overflow-sideways"].into_iter(),
            &Theme::new(),
        );
        assert!(reported("overflow-sideways"));
    }

    // `style_gen.rs`, regenerated from gpui's rustdoc.
    #[test]
    fn styled_methods_are_classes_too() {
        use crate::style_gen::refinement;
        for class in [
            "w-1/2",
            "-mt-2",
            "p-0.5",
            "rounded-t-lg",
            "cursor-grab",
            "gap-x-3",
        ] {
            assert!(refinement(class).is_some(), "{class}");
        }
        // Outside the stable categories, or not a method without arguments.
        for class in ["debug", "visible", "bg", "w"] {
            assert!(refinement(class).is_none(), "{class}");
        }
        for class in ["rounded-tl-xl", "inset-0", "whitespace-nowrap"] {
            apply(
                tauri_plugin_gpui::gpui::div(),
                [class].into_iter(),
                &Theme::new(),
            );
            assert!(!reported(class), "{class} reported as unsupported");
        }
    }

    // Tailwind's bare side borders are 1px, like `border`.
    #[test]
    fn side_borders_without_a_width_are_one_pixel() {
        for class in [
            "border-t", "border-b", "border-l", "border-r", "border-x", "border-y",
        ] {
            apply(
                tauri_plugin_gpui::gpui::div(),
                [class].into_iter(),
                &Theme::new(),
            );
            assert!(!reported(class), "{class} reported as unsupported");
        }
    }

    // GPUI panics on a family it can't resolve: font-mono and font-sans name
    // fonts each platform has (Android: the ones tauri-plugin-gpui loads).
    #[test]
    fn font_families_are_the_platforms_own() {
        let theme = Theme::new();
        let family = |class: &str| styled(class, &theme).text.font_family;
        assert_eq!(family("font-mono").as_deref(), Some(MONO));
        assert_eq!(family("font-sans").as_deref(), Some(SANS));
        assert_ne!(MONO, "monospace");
    }

    #[test]
    fn tailwind_palette_colors_and_bracketed_alpha() {
        let theme = Theme::new();
        assert_eq!(color("zinc-50", &theme), Some(Hsla::from(rgb(0xfafafa))));
        assert_eq!(color("blue-600", &theme), Some(Hsla::from(rgb(0x2563eb))));
        assert_eq!(color("rose-950", &theme), Some(Hsla::from(rgb(0x4c0519))));
        assert_eq!(color("zinc-1000", &theme), None);
        let alpha = color("black/[.06]", &theme).map(|c| c.a).unwrap();
        assert!((alpha - 0.06).abs() < 1e-6, "{alpha}");
        // A theme token wins over the palette.
        let themed = Theme::from([("red-500".into(), "#000000".into())]);
        assert_eq!(color("red-500", &themed), Some(Hsla::from(rgb(0x000000))));
    }

    #[test]
    fn named_max_widths_line_heights_and_bracketed_text_sizes() {
        use gpui::Styled as _;
        let theme = Theme::new();
        let expect = |f: fn(gpui::Div) -> gpui::Div| f(gpui::div()).style().clone();
        assert_eq!(styled("max-w-3xl", &theme), expect(|d| d.max_w(px(768.))));
        assert_eq!(styled("max-w-xs", &theme), expect(|d| d.max_w(px(320.))));
        assert_eq!(
            styled("leading-8", &theme),
            expect(|d| d.line_height(px(32.)))
        );
        assert_eq!(
            styled("leading-tight", &theme),
            expect(|d| d.line_height(relative(1.25)))
        );
        assert_eq!(
            styled("text-[0.9em]", &theme),
            expect(|d| d.text_size(gpui::rems(0.9)))
        );
        assert_eq!(
            styled("text-[14px]", &theme),
            expect(|d| d.text_size(px(14.)))
        );
    }

    // Classes for what GPUI does anyway (antialiasing, solid borders) or
    // does another way (transitions: `animate-*`) are accepted silently.
    #[test]
    fn classes_with_nothing_to_do_are_not_reported() {
        for class in [
            "antialiased",
            "subpixel-antialiased",
            "border-solid",
            "transition-colors",
            "transition",
            "duration-200",
            "ease-in-out",
        ] {
            apply(gpui::div(), [class].into_iter(), &Theme::new());
            assert!(!reported(class), "{class} reported as unsupported");
        }
    }

    #[test]
    fn spacing_uses_the_tailwind_scale() {
        assert_eq!(spacing("4"), Some(16.));
        assert_eq!(spacing("0.5"), Some(2.));
        assert_eq!(spacing("[13px]"), Some(13.));
        assert_eq!(spacing("px"), Some(1.));
        assert_eq!(spacing("primary"), None);
    }

    use tauri_plugin_gpui::gpui::{self, AbsoluteLength, DefiniteLength, Length, StyleRefinement};

    fn styled(classes: &str, theme: &Theme) -> StyleRefinement {
        let mut div = apply(gpui::div(), classes.split_whitespace(), theme);
        div.style().clone()
    }

    fn definite(pixels: f32) -> Option<DefiniteLength> {
        Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(px(pixels))))
    }

    #[test]
    fn display_and_grid_classes_match_gpuis_methods() {
        use gpui::Styled as _;
        let theme = Theme::new();
        let expect = |f: fn(gpui::Div) -> gpui::Div| f(gpui::div()).style().clone();
        assert_eq!(styled("hidden", &theme), expect(|d| d.hidden()));
        assert_eq!(styled("block", &theme), expect(|d| d.block()));
        assert_eq!(styled("grid-cols-3", &theme), expect(|d| d.grid_cols(3)));
        assert_eq!(styled("grid-rows-2", &theme), expect(|d| d.grid_rows(2)));
        assert_eq!(styled("col-span-2", &theme), expect(|d| d.col_span(2)));
        assert_eq!(styled("row-span-4", &theme), expect(|d| d.row_span(4)));
        assert_eq!(styled("col-start-2", &theme), expect(|d| d.col_start(2)));
        assert_eq!(styled("row-start-3", &theme), expect(|d| d.row_start(3)));
        for class in ["hidden", "block", "grid-cols-12", "col-span-3"] {
            assert!(!reported(class), "{class} reported as unsupported");
        }
    }

    #[test]
    fn spacing_utilities_set_their_sides() {
        let s = styled("p-4 px-2 mt-1 gap-3", &Theme::new());
        // `px-2` comes after `p-4`, so it wins on the horizontal sides.
        assert_eq!(s.padding.top, definite(16.));
        assert_eq!(s.padding.bottom, definite(16.));
        assert_eq!(s.padding.left, definite(8.));
        assert_eq!(s.padding.right, definite(8.));
        assert_eq!(s.margin.top, Some(gpui::Length::Definite(px(4.).into())));
        assert_eq!(s.gap.width, definite(12.));
        assert_eq!(s.gap.height, definite(12.));
    }

    #[test]
    fn sizes_take_the_scale_arbitrary_pixels_and_percentages() {
        let theme = Theme::new();
        let s = styled("w-8 h-[13px]", &theme);
        assert_eq!(s.size.width, Some(Length::Definite(px(32.).into())));
        assert_eq!(s.size.height, Some(Length::Definite(px(13.).into())));
        let s = styled("w-[40%] h-[75%]", &theme);
        assert_eq!(s.size.width, Some(Length::Definite(relative(0.4))));
        assert_eq!(s.size.height, Some(Length::Definite(relative(0.75))));
        assert_eq!(
            styled("w-full", &theme).size.width,
            Some(relative(1.).into())
        );
        assert_eq!(
            styled("size-4", &theme).size.height,
            Some(Length::Definite(px(16.).into()))
        );
    }

    #[test]
    fn later_utilities_override_earlier_ones() {
        let s = styled("opacity-50 opacity-25", &Theme::new());
        assert_eq!(s.opacity, Some(0.25));
    }

    #[test]
    fn colours_apply_by_prefix() {
        let theme = Theme::from([("primary".into(), "#2563eb".into())]);
        let s = styled("bg-primary text-white border-[#ff0000]", &theme);
        assert_eq!(s.background, Some(Hsla::from(rgb(0x2563eb)).into()));
        assert_eq!(s.text.color, Some(Hsla::from(rgb(0xffffff))));
        assert_eq!(s.border_color, Some(Hsla::from(rgb(0xff0000))));
    }

    #[test]
    fn unknown_colours_and_sizes_are_reported_not_applied() {
        let s = styled("bg-nonexistent-token p-wat", &Theme::new());
        assert!(s.background.is_none());
        assert!(s.padding.top.is_none());
        assert!(reported("bg-nonexistent-token"));
        assert!(reported("p-wat"));
    }

    #[test]
    fn colours_accept_alpha_and_eight_digit_hex() {
        let theme = Theme::from([("shade".into(), "#00000080".into())]);
        let shade = color("shade", &theme).unwrap();
        assert!((shade.a - 128. / 255.).abs() < 1e-6);
        assert_eq!(color("transparent", &theme).map(|c| c.a), Some(0.));
        // Alpha multiplies the colour's own.
        let faded = color("shade/50", &theme).unwrap();
        assert!((faded.a - 64. / 255.).abs() < 1e-3);
        assert_eq!(color("black/25", &theme).map(|c| c.a), Some(0.25));
    }

    #[test]
    fn malformed_colours_are_none() {
        let theme = Theme::from([
            ("short".into(), "#fff".into()),
            ("nohash".into(), "ffffff".into()),
            ("nothex".into(), "#gggggg".into()),
        ]);
        for value in ["short", "nohash", "nothex", "[red]", "[#12]", "white/x", ""] {
            assert_eq!(color(value, &theme), None, "{value}");
        }
    }

    #[test]
    fn variant_classes_keep_their_inner_colons() {
        // Only the first colon splits off the variant; unknown variants and
        // prefixed classes are no one's base class.
        assert_eq!(
            for_variant("hover:bg-[#fff]", Variant::Hover).collect::<Vec<_>>(),
            ["bg-[#fff]"]
        );
        assert_eq!(for_variant("md:p-2", Variant::Base).count(), 0);
        assert_eq!(for_variant("", Variant::Base).count(), 0);
        assert_eq!(
            for_variant("  a   b ", Variant::Base).collect::<Vec<_>>(),
            ["a", "b"]
        );
    }

    #[test]
    fn plain_utilities_set_the_layout() {
        let s = styled("flex-col items-center justify-between", &Theme::new());
        assert_eq!(s.display, Some(gpui::Display::Flex));
        assert_eq!(s.flex_direction, Some(gpui::FlexDirection::Column));
        assert_eq!(s.align_items, Some(gpui::AlignItems::Center));
        assert_eq!(s.justify_content, Some(gpui::JustifyContent::SpaceBetween));
        let s = styled("rounded-lg font-bold", &Theme::new());
        assert_eq!(s.text.font_weight, Some(FontWeight::BOLD));
        assert_eq!(
            s.corner_radii.top_left,
            Some(AbsoluteLength::Pixels(px(8.)))
        );
    }
}
