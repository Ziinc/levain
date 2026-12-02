//! gpui-bootstrap's stateless components (Bootstrap 5's look, on gpui-kit),
//! as `bs-*` tags. Behind the `components-gpui-bootstrap` feature; the app
//! reaches them through the language package's generated types (from
//! `components/gpui-bootstrap.json`).

use gpui_bootstrap::{
    Variant,
    alert::Alert,
    badge::Badge,
    button::Button,
    card::Card,
    close_button::CloseButton,
    progress::{Progress, ProgressBar},
    spinner::Spinner,
    text::{Heading, Lead, Muted},
};
use tauri_plugin_gpui::gpui::{self, AnyElement, IntoElement, ParentElement, SharedString};

use super::{Attr, AttrType, Component, Props, Set};

const CLASS: Attr = Attr {
    name: "class",
    ty: AttrType::String,
    required: false,
    doc: "Layout and style classes, as on a `<div>`.",
};

const VARIANTS: &[&str] = &[
    "primary",
    "secondary",
    "success",
    "info",
    "warning",
    "danger",
    "light",
    "dark",
];

const VARIANT: Attr = Attr {
    name: "variant",
    ty: AttrType::Enum(VARIANTS),
    required: false,
    doc: "Its Bootstrap colour. Primary unless set.",
};

pub const SET: Set = Set {
    name: "gpui-bootstrap",
    components: &[
        Component {
            tag: "bs-button",
            doc: "A Bootstrap button (`.btn`), labelled by its text.",
            attrs: &[
                VARIANT,
                Attr {
                    name: "outline",
                    ty: AttrType::Boolean,
                    required: false,
                    doc: "`.btn-outline-*`: a border without a fill.",
                },
                Attr {
                    name: "size",
                    ty: AttrType::Enum(&["small", "large"]),
                    required: false,
                    doc: "`.btn-sm` or `.btn-lg`.",
                },
                Attr {
                    name: "disabled",
                    ty: AttrType::Boolean,
                    required: false,
                    doc: "Greyed out; clicks do nothing.",
                },
                CLASS,
            ],
            events: &["click"],
            children: true,
            render: button,
        },
        Component {
            tag: "bs-close-button",
            doc: "Bootstrap's close button (`.btn-close`), named by its `aria-label`.",
            attrs: &[
                Attr {
                    name: "white",
                    ty: AttrType::Boolean,
                    required: false,
                    doc: "`.btn-close-white`, for dark backgrounds.",
                },
                Attr {
                    name: "disabled",
                    ty: AttrType::Boolean,
                    required: false,
                    doc: "Greyed out; clicks do nothing.",
                },
            ],
            events: &["click"],
            children: false,
            render: close_button,
        },
        Component {
            tag: "bs-badge",
            doc: "A small label (`.badge`), its text the badge's.",
            attrs: &[
                VARIANT,
                Attr {
                    name: "pill",
                    ty: AttrType::Boolean,
                    required: false,
                    doc: "`.rounded-pill`: fully rounded ends.",
                },
                CLASS,
            ],
            events: &[],
            children: true,
            render: badge,
        },
        Component {
            tag: "bs-alert",
            doc: "A message box (`.alert`) holding its children.",
            attrs: &[
                VARIANT,
                Attr {
                    name: "heading",
                    ty: AttrType::String,
                    required: false,
                    doc: "`.alert-heading`, above the children.",
                },
                CLASS,
            ],
            events: &[],
            children: true,
            render: alert,
        },
        Component {
            tag: "bs-card",
            doc: "A card (`.card`) holding its children.",
            attrs: &[
                Attr {
                    name: "title",
                    ty: AttrType::String,
                    required: false,
                    doc: "`.card-title`.",
                },
                Attr {
                    name: "subtitle",
                    ty: AttrType::String,
                    required: false,
                    doc: "`.card-subtitle`.",
                },
                CLASS,
            ],
            events: &[],
            children: true,
            render: card,
        },
        Component {
            tag: "bs-progress",
            doc: "A progress bar (`.progress`), named by its `aria-label`.",
            attrs: &[
                Attr {
                    name: "value",
                    ty: AttrType::Number,
                    required: false,
                    doc: "How far along, 0 to 100.",
                },
                VARIANT,
                Attr {
                    name: "label",
                    ty: AttrType::String,
                    required: false,
                    doc: "Text on the bar.",
                },
                CLASS,
            ],
            events: &[],
            children: false,
            render: progress,
        },
        Component {
            tag: "bs-spinner",
            doc: "A loading spinner (`.spinner-border`, or `.spinner-grow` with `grow`).",
            attrs: &[
                VARIANT,
                Attr {
                    name: "grow",
                    ty: AttrType::Boolean,
                    required: false,
                    doc: "A growing dot instead of a spinning ring.",
                },
                Attr {
                    name: "small",
                    ty: AttrType::Boolean,
                    required: false,
                    doc: "`.spinner-border-sm`.",
                },
                CLASS,
            ],
            events: &[],
            children: false,
            render: spinner,
        },
        Component {
            tag: "bs-heading",
            doc: "A Bootstrap heading (`h1`–`h6`), its text the heading's.",
            attrs: &[Attr {
                name: "level",
                ty: AttrType::Number,
                required: false,
                doc: "1 to 6; 1 unless set.",
            }],
            events: &[],
            children: true,
            render: heading,
        },
        Component {
            tag: "bs-lead",
            doc: "A lead paragraph (`.lead`), its text the paragraph's.",
            attrs: &[],
            events: &[],
            children: true,
            render: lead,
        },
        Component {
            tag: "bs-muted",
            doc: "Secondary text (`.text-body-secondary`).",
            attrs: &[],
            events: &[],
            children: true,
            render: muted,
        },
    ],
};

fn variant(props: &Props) -> Variant {
    match props.get("variant") {
        Some("secondary") => Variant::Secondary,
        Some("success") => Variant::Success,
        Some("info") => Variant::Info,
        Some("warning") => Variant::Warning,
        Some("danger") => Variant::Danger,
        Some("light") => Variant::Light,
        Some("dark") => Variant::Dark,
        _ => Variant::Primary,
    }
}

fn id(props: &Props) -> SharedString {
    SharedString::from(props.path.to_owned())
}

fn button(props: Props, _: &mut gpui::Window, _: &mut gpui::App) -> AnyElement {
    let mut button = Button::new(id(&props))
        .variant(variant(&props))
        .disabled(props.flag("disabled"));
    if props.flag("outline") {
        button = button.outline();
    }
    button = match props.get("size") {
        Some("small") => button.small(),
        Some("large") => button.large(),
        _ => button,
    };
    if let Some(click) = props.on_click() {
        button = button.on_click(click);
    }
    let button = props.styled(button);
    button.children(props.children).into_any_element()
}

fn close_button(props: Props, _: &mut gpui::Window, _: &mut gpui::App) -> AnyElement {
    let mut close = CloseButton::new(id(&props))
        .white(props.flag("white"))
        .disabled(props.flag("disabled"));
    if let Some(click) = props.on_click() {
        close = close.on_click(click);
    }
    close.into_any_element()
}

fn badge(props: Props, _: &mut gpui::Window, _: &mut gpui::App) -> AnyElement {
    let badge = Badge::new(props.text.clone())
        .variant(variant(&props))
        .pill(props.flag("pill"));
    props.styled(badge).into_any_element()
}

fn alert(props: Props, _: &mut gpui::Window, _: &mut gpui::App) -> AnyElement {
    let mut alert = Alert::new(id(&props)).variant(variant(&props));
    if let Some(heading) = props.get("heading") {
        alert = alert.heading(heading.to_owned());
    }
    let alert = props.styled(alert);
    alert.children(props.children).into_any_element()
}

fn card(props: Props, _: &mut gpui::Window, _: &mut gpui::App) -> AnyElement {
    let mut card = Card::new();
    if let Some(title) = props.get("title") {
        card = card.title(title.to_owned());
    }
    if let Some(subtitle) = props.get("subtitle") {
        card = card.subtitle(subtitle.to_owned());
    }
    let card = props.styled(card);
    card.children(props.children).into_any_element()
}

fn progress(props: Props, _: &mut gpui::Window, _: &mut gpui::App) -> AnyElement {
    let mut bar = ProgressBar::new(props.number("value").unwrap_or(0.)).variant(variant(&props));
    if let Some(label) = props.get("label") {
        bar = bar.label(label.to_owned());
    }
    let mut progress = Progress::new(id(&props)).bar(bar);
    if let Some(label) = props.get("aria-label") {
        progress = progress.accessibility_label(label.to_owned());
    }
    props.styled(progress).into_any_element()
}

fn spinner(props: Props, _: &mut gpui::Window, _: &mut gpui::App) -> AnyElement {
    let mut spinner = Spinner::new().variant(variant(&props));
    if props.flag("grow") {
        spinner = spinner.grow();
    }
    if props.flag("small") {
        spinner = spinner.small();
    }
    props.styled(spinner).into_any_element()
}

fn heading(props: Props, _: &mut gpui::Window, _: &mut gpui::App) -> AnyElement {
    let level = props.number("level").map_or(1, |n| n.clamp(1., 6.) as u8);
    Heading::new(level, props.text.clone()).into_any_element()
}

fn lead(props: Props, _: &mut gpui::Window, _: &mut gpui::App) -> AnyElement {
    Lead::new(props.text.clone()).into_any_element()
}

fn muted(props: Props, _: &mut gpui::Window, _: &mut gpui::App) -> AnyElement {
    Muted::new(props.text.clone()).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn is_compiled_in() {
        assert!(
            super::super::sets()
                .iter()
                .any(|set| set.name == "gpui-bootstrap")
        );
        assert_eq!(
            super::super::find("bs-button").map(|c| c.tag),
            Some("bs-button")
        );
    }

    #[test]
    fn every_tag_is_prefixed() {
        assert!(SET.components.iter().all(|c| c.tag.starts_with("bs-")));
    }

    // `components/gpui-bootstrap.json` is written from
    // `<host> --manifest gpui-bootstrap`; the language packages generate
    // their types from it.
    #[test]
    fn matches_the_committed_manifest() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../components/gpui-bootstrap.json"
        );
        let committed = std::fs::read_to_string(path).unwrap_or_else(|e| {
            panic!("{path}: {e}; regenerate it with `<host> --manifest gpui-bootstrap`")
        });
        let committed: Value = serde_json::from_str(&committed).unwrap();
        assert_eq!(
            super::super::manifest_of("gpui-bootstrap").unwrap(),
            committed,
            "out of date; regenerate it with `<host> --manifest gpui-bootstrap`"
        );
    }
}
