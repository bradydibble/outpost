//! Native, display-only Markdown for the administrator's login notice.
use gtk::{Box as GtkBox, Label, Orientation, Overlay, gdk, glib, prelude::*};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

const BANNER_MARGIN: i32 = 24;
const BANNER_GAP: i32 = 16;

/// Only fixed Pango tags enter the output. Source HTML is escaped, links have
/// no activation target, and images contribute alt text without loading data.
fn markup(source: &str) -> String {
    let mut out = String::new();
    let mut lists: Vec<Option<u64>> = Vec::new();
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let source = without_link_definitions(source, options);
    for event in Parser::new_ext(&source, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    line_break(&mut out, 2);
                    let size = match level {
                        HeadingLevel::H1 => "x-large",
                        HeadingLevel::H2 => "large",
                        _ => "medium",
                    };
                    out.push_str(&format!("<span weight=\"bold\" size=\"{size}\">"));
                }
                Tag::Strong => out.push_str("<b>"),
                Tag::Emphasis => out.push_str("<i>"),
                Tag::Strikethrough => out.push_str("<s>"),
                Tag::CodeBlock(kind) => {
                    line_break(&mut out, 1);
                    out.push_str("<tt>");
                    // "~~~ WARNING ~~~" opens a code block, its text is the name of a language.
                    if let CodeBlockKind::Fenced(name) = kind
                        && !name.is_empty()
                    {
                        out.push_str(&glib::markup_escape_text(&name));
                        out.push('\n');
                    }
                }
                Tag::BlockQuote(_) => {
                    line_break(&mut out, 1);
                    out.push_str("<i>│ ");
                }
                Tag::List(start) => {
                    line_break(&mut out, 1);
                    lists.push(start);
                }
                Tag::Item => {
                    line_break(&mut out, 1);
                    out.push_str(&"  ".repeat(lists.len().saturating_sub(1)));
                    match lists.last_mut() {
                        Some(Some(number)) => {
                            out.push_str(&format!("{number}. "));
                            *number = number.saturating_add(1);
                        }
                        _ => out.push_str("• "),
                    }
                }
                // Keep labels and alt text, never create clickable GTK links.
                Tag::Link { .. } | Tag::Image { .. } => {}
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(_) => {
                    out.push_str("</span>");
                    line_break(&mut out, 2);
                }
                TagEnd::Strong => out.push_str("</b>"),
                TagEnd::Emphasis => out.push_str("</i>"),
                TagEnd::Strikethrough => out.push_str("</s>"),
                TagEnd::CodeBlock => {
                    out.push_str("</tt>");
                    line_break(&mut out, 2);
                }
                TagEnd::BlockQuote(_) => {
                    out.push_str("</i>");
                    line_break(&mut out, 2);
                }
                TagEnd::List(_) => {
                    lists.pop();
                    line_break(&mut out, if lists.is_empty() { 2 } else { 1 });
                }
                TagEnd::Item => line_break(&mut out, 1),
                TagEnd::Paragraph => line_break(&mut out, if lists.is_empty() { 2 } else { 1 }),
                _ => {}
            },
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                out.push_str(&glib::markup_escape_text(&text));
            }
            Event::Code(text) => {
                out.push_str("<tt>");
                out.push_str(&glib::markup_escape_text(&text));
                out.push_str("</tt>");
            }
            // A configured line break stays one, a required notice keeps its form.
            Event::SoftBreak | Event::HardBreak => out.push('\n'),
            Event::Rule => {
                line_break(&mut out, 1);
                out.push_str("────────");
                line_break(&mut out, 2);
            }
            Event::TaskListMarker(done) => out.push_str(if done { "☑ " } else { "☐ " }),
            _ => {}
        }
    }
    let out = out.trim_end_matches('\n');
    let visible =
        gtk::pango::parse_markup(out, '\0').is_ok_and(|(_, text, _)| !text.trim().is_empty());
    if !visible {
        // A text such as "#" would leave an empty box. Show it as written.
        return glib::markup_escape_text(&source).into();
    }
    out.to_owned()
}

/// Markdown takes a line such as "[WARNING]: private" for the target of a link and
/// hides it. A backslash keeps it text.
fn without_link_definitions(source: &str, options: Options) -> String {
    let mut source = source.to_owned();
    while let Some(start) = Parser::new_ext(&source, options)
        .reference_definitions()
        .iter()
        .map(|(_, definition)| definition.span.start)
        .min()
    {
        source.insert(start, '\\');
    }
    source
}

fn line_break(out: &mut String, count: usize) {
    if !out.is_empty() {
        let present = out.chars().rev().take_while(|c| *c == '\n').count();
        for _ in present..count {
            out.push('\n');
        }
    }
}
pub(super) fn install(
    content: &Overlay,
    text: &str,
    form: &GtkBox,
    clock: &GtkBox,
) -> gtk::ScrolledWindow {
    let label = Label::new(None);
    label.set_markup(&markup(text));
    label.set_xalign(0.0);
    label.set_max_width_chars(100);
    label.set_wrap(true);
    // A word longer than the free space breaks too.
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    let banner = gtk::ScrolledWindow::new();
    banner.add_css_class("administrator-banner");
    banner.set_hscrollbar_policy(gtk::PolicyType::Never);
    banner.set_propagate_natural_width(true);
    banner.set_propagate_natural_height(true);
    // The scroll bar stays visible, so a person sees that the text goes on.
    banner.set_overlay_scrolling(false);
    banner.set_child(Some(&label));
    // The arrow and Page keys scroll it after Tab. A short text needs no Tab stop.
    banner.set_focusable(false);
    let weak = banner.downgrade();
    banner.vadjustment().connect_changed(move |text| {
        if let Some(banner) = weak.upgrade() {
            banner.set_focusable(text.upper() > text.page_size());
        }
    });
    let keys = gtk::EventControllerKey::new();
    let position = banner.vadjustment();
    keys.connect_key_pressed(move |_, key, _, _| {
        let step = match key {
            gdk::Key::Up => -position.step_increment(),
            gdk::Key::Down => position.step_increment(),
            _ => return glib::Propagation::Proceed,
        };
        position.set_value(position.value() + step);
        glib::Propagation::Stop
    });
    banner.add_controller(keys);
    let (widget, form, clock) = (banner.clone(), form.clone(), clock.clone());
    content.connect_get_child_position(move |content, child| {
        if child != &widget {
            return None;
        }
        let natural = |widget: &gtk::Widget, orientation| widget.measure(orientation, -1).1;
        let beside_clock = content.width()
            - 2 * (natural(clock.upcast_ref(), Orientation::Horizontal) + 2 * BANNER_MARGIN);
        let above_form = (content.height() - natural(form.upcast_ref(), Orientation::Vertical)) / 2
            - BANNER_MARGIN
            - BANNER_GAP;
        let (least, most, _, _) = child.measure(Orientation::Horizontal, -1);
        let room = above_form.max(32);
        // A text that scrolls needs the width of the scroll bar too.
        let most = if child.measure(Orientation::Vertical, most).1 > room {
            most + natural(widget.vscrollbar().upcast_ref(), Orientation::Horizontal)
        } else {
            most
        };
        let width = most.min(beside_clock).max(least);
        // Markdown headings and code can have different line heights. Let the
        // native viewport scroll at the available pixel boundary.
        let height = child.measure(Orientation::Vertical, width).1.min(room);
        Some(gdk::Rectangle::new(
            (content.width() - width) / 2,
            BANNER_MARGIN,
            width,
            height,
        ))
    });
    content.add_overlay(&banner);
    banner
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(markdown: &str) -> String {
        gtk::pango::parse_markup(&markup(markdown), '\0')
            .expect("renderer must produce valid Pango markup")
            .1
            .to_string()
    }

    #[test]
    fn renders_headings_nested_emphasis_lists_and_code() {
        let source = "# Notice\n\n**Bold and *italic*** with `a < b` and ~~old~~.\n\n- First\n- Second\n\n3. Third\n4. Fourth\n\n> Quoted\n\n```\n<b>literal</b>\n```";
        let rendered = markup(source);
        assert!(rendered.contains("weight=\"bold\" size=\"x-large\""));
        assert!(rendered.contains("<b>Bold and <i>italic</i></b>"));
        assert!(rendered.contains("<tt>a &lt; b</tt>"));
        assert!(rendered.contains("<s>old</s>"));
        let plain = text(source);
        for expected in [
            "Notice",
            "• First\n• Second",
            "3. Third\n4. Fourth",
            "│ Quoted",
            "<b>literal</b>",
        ] {
            assert!(plain.contains(expected), "{plain:?} lacks {expected}");
        }
    }

    #[test]
    fn html_links_images_and_unicode_remain_inert_text() {
        let source = "**Préavis 日本語** & <span size=\"99999\">literal</span> [Help](file:///etc/shadow) ![Logo](https://example.invalid/image.png)";
        let rendered = markup(source);
        assert!(!rendered.contains("<a "));
        assert!(!rendered.contains("file:///"));
        assert!(!rendered.contains("https://"));
        assert!(!rendered.contains("<span size=\"99999\">"));
        assert_eq!(
            text(source),
            "Préavis 日本語 & <span size=\"99999\">literal</span> Help Logo"
        );
        assert_eq!(
            text("<script>alert('x')</script>"),
            "<script>alert('x')</script>"
        );
    }

    #[test]
    fn plain_text_escapes_and_incomplete_markdown_are_readable() {
        for source in [
            "Authorized use only.",
            "**unfinished",
            "C:\\network",
            "<broken",
            "[WARNING]: private",
            "#",
            "![](logo.png)",
            "",
            "x & y",
        ] {
            assert_eq!(text(source), source);
        }
        assert_eq!(text(r"\*literal\*"), "*literal*");
        assert_eq!(text("- [x] Read\n- [ ] Agree"), "• ☑ Read\n• ☐ Agree");
        assert_eq!(text("A  \nB"), "A\nB");
        assert_eq!(
            text("The conditions:\n-The first\n-The second"),
            "The conditions:\n-The first\n-The second"
        );
    }

    #[test]
    fn no_word_of_a_notice_gets_lost() {
        let lines = [
            "[WARNING]: private",
            "[WARNING]: again",
            "~~~ NOTICE ~~~",
            "```text",
            "# Heading #",
            "=====",
            "-----",
            "* starred *",
            "1) first",
            "> quoted",
            "    indented",
            "<!-- comment -->",
            "| cell | cell2 |",
            "[^1]: footnote",
            "_under_ __score__",
            "",
        ];
        let words = |text: &str| {
            text.split(|c: char| !c.is_alphanumeric())
                // Markdown counts the numbers of a list itself.
                .filter(|word| word.contains(char::is_alphabetic))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        for first in lines {
            for second in lines {
                for third in lines {
                    let source = format!("{first}\n{second}\n{third}");
                    assert_eq!(words(&text(&source)), words(&source), "{source:?}");
                }
            }
        }
    }

    #[test]
    #[ignore = "requires an isolated GTK display"]
    fn native_markdown_banner_is_bounded() {
        gtk::init().unwrap();
        let provider = gtk::CssProvider::new();
        provider.load_from_data(&crate::stylesheet());
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().unwrap(),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER,
        );
        for (width, height) in [(1024, 600), (1280, 800)] {
            let content = Overlay::new();
            content.set_size_request(width, height);
            let form = GtkBox::new(Orientation::Vertical, 0);
            form.set_size_request(394, 400);
            form.set_halign(gtk::Align::Center);
            form.set_valign(gtk::Align::Center);
            let clock = GtkBox::new(Orientation::Vertical, 0);
            clock.append(&Label::new(Some("Wednesday, September 30")));
            clock.set_halign(gtk::Align::End);
            clock.set_valign(gtk::Align::Start);
            clock.set_margin_end(24);
            content.add_overlay(&form);
            content.add_overlay(&clock);
            let source = format!(
                "# Authorized use\n\n{}",
                "**Bold** and *italic* notice.\n\n".repeat(40)
            );
            let banner = install(&content, &source, &form, &clock);
            let window = gtk::Window::builder().child(&content).build();
            window.present();
            for _ in 0..40 {
                while glib::MainContext::default().iteration(false) {}
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let bounds = banner.allocation();
            assert!(bounds.height() > 0);
            assert!(bounds.y() + bounds.height() < form.allocation().y());
            assert!(bounds.x() + bounds.width() < clock.allocation().x());
            let viewport = banner.child().and_downcast::<gtk::Viewport>().unwrap();
            let label = viewport.child().and_downcast::<Label>().unwrap();
            assert_eq!(label.text(), text(&source));
            assert!(label.uses_markup());
            assert!(banner.is_focusable());
            let scroll = banner.vadjustment();
            assert!(scroll.upper() > scroll.page_size());
            scroll.set_value(scroll.upper());
            assert!(scroll.value() > 0.0);
            window.close();
        }
    }
}
