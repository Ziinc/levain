//! Inline text flow: text and inline elements (`span`, `a`, `strong`…)
//! drawn as one paragraph that wraps as a whole, as a browser lays them out,
//! instead of a box per child.
//!
//! A child qualifies when it is text, or an inline tag whose classes only
//! style text (colour, weight, italics, underline) and whose children
//! qualify too. Anything with layout (`flex`, padding, a width) keeps the
//! element's children as boxes. Each inline element becomes a styled run;
//! one with `phx-click` becomes a clickable range.

use std::collections::BTreeMap;
use std::ops::Range;

use tauri_plugin_gpui::gpui::{
    FontStyle, FontWeight, HighlightStyle, StrikethroughStyle, UnderlineStyle, px, rgb,
};

use crate::style::{self, Theme};
use crate::view::Node;

const INLINE_TAGS: &[&str] = &[
    "span", "a", "strong", "b", "em", "i", "code", "small", "mark", "u", "s", "del", "ins", "sub",
    "sup", "abbr", "kbd", "q", "cite", "time",
];

/// Class prefixes that only style text: they keep an element inline.
const TEXT_CLASSES: &[&str] = &[
    "text-",
    "font-",
    "italic",
    "not-italic",
    "underline",
    "no-underline",
    "line-through",
    "leading-",
    "tracking-",
    "bg-",
    "decoration-",
    "transition",
    "duration-",
    "ease-",
    "antialiased",
];

/// Paragraph text and the inline elements in it, innermost first.
#[derive(Debug, Default)]
pub struct Flow<'a> {
    pub text: String,
    pub runs: Vec<Run<'a>>,
}

#[derive(Debug)]
pub struct Run<'a> {
    pub range: Range<usize>,
    pub tag: &'a str,
    pub attrs: &'a BTreeMap<String, String>,
}

/// `children` as one paragraph, when there is text to flow and every child
/// can flow with it.
pub fn flow(children: &[Node]) -> Option<Flow<'_>> {
    let text = children
        .iter()
        .any(|c| matches!(c, Node::Text(t) if !t.trim().is_empty()));
    let elements = children.iter().any(|c| matches!(c, Node::Element { .. }));
    if !(text && elements) {
        return None;
    }
    let mut flow = Flow::default();
    for child in children {
        push(&mut flow, child)?;
    }
    Some(flow)
}

fn push<'a>(flow: &mut Flow<'a>, node: &'a Node) -> Option<()> {
    match node {
        Node::Text(text) => flow.text.push_str(text),
        Node::Element {
            tag,
            attrs,
            children,
        } => {
            if !INLINE_TAGS.contains(&tag.as_str()) || !inline_attrs(attrs) {
                return None;
            }
            let start = flow.text.len();
            for child in children {
                push(flow, child)?;
            }
            flow.runs.push(Run {
                range: start..flow.text.len(),
                tag,
                attrs,
            });
        }
    }
    Some(())
}

fn inline_attrs(attrs: &BTreeMap<String, String>) -> bool {
    attrs.iter().all(|(name, value)| match name.as_str() {
        "class" => value.split_whitespace().all(|class| {
            let base = class.rsplit(':').next().unwrap_or(class);
            TEXT_CLASSES.iter().any(|p| base.starts_with(p))
        }),
        "phx-click" | "href" | "target" | "rel" | "title" | "id" | "lang" | "aria-label" => true,
        other => other.starts_with("phx-value-") || other.starts_with("data-"),
    })
}

/// A flow's styles, and its clickable ranges with their runs' indices.
pub type Segments = (
    Vec<(Range<usize>, HighlightStyle)>,
    Vec<(Range<usize>, usize)>,
);

/// The flow's styles and clickable ranges, as sorted ranges that do not
/// overlap: where elements nest, the innermost wins. Each click is the index
/// of its run in `flow.runs`.
pub fn segments(flow: &Flow, theme: &Theme) -> Segments {
    let mut bounds: Vec<usize> = flow
        .runs
        .iter()
        .flat_map(|r| [r.range.start, r.range.end])
        .collect();
    bounds.sort_unstable();
    bounds.dedup();
    let mut styles = Vec::new();
    let mut clicks: Vec<(Range<usize>, usize)> = Vec::new();
    for pair in bounds.windows(2) {
        let range = pair[0]..pair[1];
        // Outermost first, so inner runs refine it.
        let covering: Vec<(usize, &Run)> = flow
            .runs
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, r)| r.range.start <= range.start && range.end <= r.range.end)
            .collect();
        if covering.is_empty() {
            continue;
        }
        let mut highlight = HighlightStyle::default();
        for (_, run) in &covering {
            refine(&mut highlight, run, theme);
        }
        if highlight != HighlightStyle::default() {
            styles.push((range.clone(), highlight));
        }
        if let Some((index, _)) = covering
            .iter()
            .rev()
            .find(|(_, r)| r.attrs.contains_key("phx-click"))
        {
            match clicks.last_mut() {
                Some((last, i)) if *i == *index && last.end == range.start => last.end = range.end,
                _ => clicks.push((range, *index)),
            }
        }
    }
    (styles, clicks)
}

/// A run's look: its tag's (`strong` is bold, `em` italic) then its classes.
fn refine(h: &mut HighlightStyle, run: &Run, theme: &Theme) {
    let underline = || UnderlineStyle {
        thickness: px(1.),
        color: None,
        wavy: false,
    };
    let strike = || StrikethroughStyle {
        thickness: px(1.),
        color: None,
    };
    match run.tag {
        "strong" | "b" => h.font_weight = Some(FontWeight::BOLD),
        "em" | "i" | "cite" => h.font_style = Some(FontStyle::Italic),
        "u" | "ins" => h.underline = Some(underline()),
        "s" | "del" => h.strikethrough = Some(strike()),
        "mark" => h.background_color = Some(rgb(0xfef08a).into()),
        // A highlight can't change the font: code is set off by a tint.
        "code" | "kbd" => h.background_color = style::color("black/[.06]", theme),
        _ => {}
    }
    let classes = run.attrs.get("class").map(String::as_str).unwrap_or("");
    for class in style::for_variant(classes, style::Variant::Base) {
        match class {
            "font-normal" => h.font_weight = Some(FontWeight::NORMAL),
            "font-medium" => h.font_weight = Some(FontWeight::MEDIUM),
            "font-semibold" => h.font_weight = Some(FontWeight::SEMIBOLD),
            "font-bold" => h.font_weight = Some(FontWeight::BOLD),
            "italic" => h.font_style = Some(FontStyle::Italic),
            "not-italic" => h.font_style = Some(FontStyle::Normal),
            "underline" => h.underline = Some(underline()),
            "no-underline" => h.underline = None,
            "line-through" => h.strikethrough = Some(strike()),
            _ => {
                if let Some(c) = class
                    .strip_prefix("text-")
                    .and_then(|v| style::color(v, theme))
                {
                    h.color = Some(c);
                } else if let Some(c) = class
                    .strip_prefix("bg-")
                    .and_then(|v| style::color(v, theme))
                {
                    h.background_color = Some(c);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Node {
        Node::Text(t.into())
    }

    fn el(tag: &str, attrs: &[(&str, &str)], children: Vec<Node>) -> Node {
        Node::Element {
            tag: tag.into(),
            attrs: attrs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            children,
        }
    }

    #[test]
    fn text_and_inline_elements_flow_as_one_paragraph() {
        let children = vec![
            text("Head over to "),
            el(
                "a",
                &[("class", "font-medium text-zinc-950"), ("phx-click", "go")],
                vec![text("Templates")],
            ),
            text(" or the "),
            el("strong", &[], vec![text("Learning")]),
            text(" center."),
        ];
        let flow = flow(&children).unwrap();
        assert_eq!(flow.text, "Head over to Templates or the Learning center.");
        let ranges: Vec<_> = flow.runs.iter().map(|r| (r.tag, r.range.clone())).collect();
        assert_eq!(ranges, [("a", 13..22), ("strong", 30..38)]);
        let (styles, clicks) = segments(&flow, &Theme::new());
        assert_eq!(styles[0].0, 13..22);
        assert_eq!(styles[0].1.font_weight, Some(FontWeight::MEDIUM));
        assert_eq!(styles[0].1.color, style::color("zinc-950", &Theme::new()));
        assert_eq!(
            styles[1],
            (
                30..38,
                HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                }
            )
        );
        assert_eq!(clicks, [(13..22, 0)]);
    }

    #[test]
    fn nested_runs_refine_and_the_innermost_link_clicks() {
        let children = vec![
            text("a "),
            el(
                "em",
                &[("phx-click", "outer")],
                vec![
                    text("b "),
                    el(
                        "a",
                        &[("phx-click", "inner"), ("class", "underline")],
                        vec![text("c")],
                    ),
                    text(" d"),
                ],
            ),
        ];
        let flow = flow(&children).unwrap();
        assert_eq!(flow.text, "a b c d");
        let (styles, clicks) = segments(&flow, &Theme::new());
        // `c` is italic (em) and underlined (its class).
        let c = styles.iter().find(|(r, _)| *r == (4..5)).unwrap();
        assert_eq!(c.1.font_style, Some(FontStyle::Italic));
        assert!(c.1.underline.is_some());
        // The em's own text clicks it; `c` clicks the link inside.
        let inner = flow
            .runs
            .iter()
            .position(|r| r.attrs.get("phx-click").map(String::as_str) == Some("inner"))
            .unwrap();
        let outer = flow
            .runs
            .iter()
            .position(|r| r.attrs.get("phx-click").map(String::as_str) == Some("outer"))
            .unwrap();
        assert_eq!(clicks, [(2..4, outer), (4..5, inner), (5..7, outer)]);
    }

    #[test]
    fn layout_keeps_children_as_boxes() {
        // A link styled as a button is a box.
        let button = vec![
            text("Go "),
            el(
                "a",
                &[("class", "flex h-12 px-5 rounded-full")],
                vec![text("now")],
            ),
        ];
        assert!(flow(&button).is_none());
        // A block tag.
        assert!(flow(&[text("a"), el("div", &[], vec![text("b")])]).is_none());
        // No text to flow: elements alone stay as they are.
        assert!(
            flow(&[
                el("span", &[], vec![text("a")]),
                el("span", &[], vec![text("b")])
            ])
            .is_none()
        );
        // Text alone needs no flow.
        assert!(flow(&[text("plain")]).is_none());
        // Hover and dark variants of text classes keep it inline.
        assert!(
            flow(&[
                text("x "),
                el(
                    "a",
                    &[("class", "hover:underline dark:text-zinc-50")],
                    vec![text("y")]
                )
            ])
            .is_some()
        );
    }
}
