use gtk::{Align, Box as VBox, Button, Label, Orientation, Stack, prelude::*};
fn label(text: &str, class: &str) -> Label {
    let l = Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_wrap(true);
    l.add_css_class(class);
    l
}
fn column(gap: i32) -> VBox {
    VBox::new(Orientation::Vertical, gap)
}
fn row(name: &str, detail: &str, icon: &str, action: &str) -> VBox {
    let r = VBox::new(Orientation::Horizontal, 18);
    r.add_css_class("app-row");
    let i = gtk::Image::from_icon_name(icon);
    i.set_pixel_size(32);
    r.append(&i);
    let text = column(5);
    text.set_hexpand(true);
    text.append(&label(name, "app-name"));
    text.append(&label(detail, "dim-label"));
    r.append(&text);
    let b = Button::with_label(action);
    b.set_valign(Align::Center);
    b.set_width_request(100);
    r.append(&b);
    r
}
fn main() {
    gtk::init().unwrap();
    gtk::Settings::default()
        .unwrap()
        .set_gtk_application_prefer_dark_theme(true);
    let provider = gtk::CssProvider::new();
    let colors = outpost_tokens::workspace_palette(
        outpost_tokens::Theme::Ember,
        outpost_tokens::Accent::Amber,
        outpost_tokens::Appearance::Dark,
        None,
    );
    let mut css = outpost_tokens::shell_stylesheet_for_workspace(
        outpost_tokens::Appearance::Dark,
        false,
        outpost_tokens::Theme::Ember,
        outpost_tokens::Accent::Amber,
        None,
    );
    css.push_str("window.background {background:#201b18; color:#ede6dd;} .mock-root {padding:30px;background:#201b18;} .heading {font-size:28px;font-weight:700;} .dim-label {color:#ede6dd;opacity:0.75;font-size:13px;} .app-name {font-size:16px;font-weight:600;} .section {font-size:18px;font-weight:600;} .app-row {padding:19px 20px; border-radius:12px;background:rgba(255,255,255,0.035);border:1px solid rgba(255,255,255,0.07);} .tabs button {padding:10px 20px;} .tabs button.active {background:#69513f;} .note {padding:14px 18px;background:rgba(255,255,255,0.035);border-radius:10px;} button.suggested-action {background:#edb893;color:#241b16;} .design-label {font-size:11px;letter-spacing:1px;color:#b9b2aa;}");
    css = css
        .replace("#201b18", &colors.canvas.css())
        .replace("#ede6dd", &colors.text.css())
        .replace("#b9b2aa", &colors.text_muted.css())
        .replace("#69513f", &colors.accent_soft.css())
        .replace("#edb893", &colors.accent.css())
        .replace("#241b16", &colors.canvas.css());
    provider.load_from_data(&css);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let window = gtk::Window::builder()
        .title("Applications — design prototype")
        .default_width(1060)
        .default_height(740)
        .build();
    let titlebar = gtk::HeaderBar::new();
    titlebar.set_show_title_buttons(true);
    window.set_titlebar(Some(&titlebar));
    let root = column(22);
    root.add_css_class("mock-root");
    let header = VBox::new(Orientation::Horizontal, 20);
    let titles = column(5);
    titles.set_hexpand(true);
    titles.append(&label("Applications", "heading"));
    titles.append(&label(
        "Install, manage and launch your applications.",
        "dim-label",
    ));
    header.append(&titles);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Search applications"));
    search.set_width_request(270);
    search.set_valign(Align::Center);
    header.append(&search);
    root.append(&header);
    let nav = VBox::new(Orientation::Horizontal, 6);
    nav.add_css_class("tabs");
    let stack = Stack::new();
    stack.set_vexpand(true);
    for name in ["Installed", "Discover", "Updates"] {
        let b = Button::with_label(name);
        let st = stack.clone();
        b.connect_clicked(move |_| st.set_visible_child_name(name));
        nav.append(&b);
    }
    let spacer = VBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    nav.append(&spacer);
    let settings = Button::with_label("Sources & settings");
    let st = stack.clone();
    settings.connect_clicked(move |_| st.set_visible_child_name("Sources"));
    nav.append(&settings);
    root.append(&nav);
    let installed = column(12);
    installed.append(&label("Installed for you", "section"));
    installed.append(&row(
        "Web browser",
        "Flathub · Available for your account",
        "web-browser-symbolic",
        "Open",
    ));
    installed.append(&row(
        "Document editor",
        "Flathub · Available for your account",
        "x-office-document-symbolic",
        "Open",
    ));
    installed.append(&row(
        "Company tools",
        "Organization catalog · Managed installation",
        "network-workgroup-symbolic",
        "Details",
    ));
    installed.append(&label(
        "Application names and states shown here are design fixtures.",
        "dim-label",
    ));
    stack.add_named(&installed, Some("Installed"));
    let discover = column(12);
    discover.append(&label("Find your next tool", "section"));
    discover.append(&label(
        "Browse applications from your enabled sources.",
        "dim-label",
    ));
    for (n, d, i) in [
        (
            "Document editor",
            "Write, review and collaborate on documents.",
            "x-office-document-symbolic",
        ),
        (
            "Web browser",
            "Browse the web and join your meetings.",
            "web-browser-symbolic",
        ),
        (
            "Image editor",
            "Create and refine images for your work.",
            "applications-graphics-symbolic",
        ),
    ] {
        let r = row(n, d, i, "View details");
        let b = r.last_child().unwrap().downcast::<Button>().unwrap();
        let st = stack.clone();
        b.connect_clicked(move |_| st.set_visible_child_name("Details"));
        discover.append(&r);
    }
    stack.add_named(&discover, Some("Discover"));
    let details = column(18);
    details.append(&label("Document editor", "heading"));
    details.append(&label(
        "Create documents, spreadsheets and presentations.",
        "dim-label",
    ));
    details.append(&row(
        "Flathub",
        "Source · Publisher information shown before installation",
        "folder-download-symbolic",
        "Install",
    ));
    details.append(&row(
        "Available for your account",
        "Application data stays within each isolated workspace.",
        "system-users-symbolic",
        "For you",
    ));
    details.append(&label("Access requested", "section"));
    details.append(&label("Network access · Files you choose\nActual permissions and download size will come from package metadata.","dim-label"));
    details.append(&label(
        "Design preview — Install performs no package operation.",
        "design-label",
    ));
    stack.add_named(&details, Some("Details"));
    let updates = column(14);
    let top = VBox::new(Orientation::Horizontal, 10);
    let t = label("2 updates available", "section");
    t.set_hexpand(true);
    top.append(&t);
    let all = Button::with_label("Update all");
    all.add_css_class("suggested-action");
    top.append(&all);
    updates.append(&top);
    updates.append(&row(
        "Document editor",
        "Ready to update · Your documents are kept",
        "x-office-document-symbolic",
        "Update",
    ));
    updates.append(&row(
        "Web browser",
        "Running · The update takes effect after you reopen it",
        "web-browser-symbolic",
        "Update",
    ));
    updates.append(&label(
        "Running applications will not be closed. Additional permissions require review.",
        "dim-label",
    ));
    stack.add_named(&updates, Some("Updates"));
    let sources = column(14);
    sources.append(&label("Sources & settings", "section"));
    sources.append(&row(
        "Flathub",
        "Enabled · Public application catalog",
        "network-server-symbolic",
        "Manage",
    ));
    sources.append(&row(
        "Organization catalog",
        "Configured by your administrator",
        "network-workgroup-symbolic",
        "Details",
    ));
    let automatic = row(
        "Automatic updates",
        "Off by default · You will be notified when updates are ready",
        "software-update-available-symbolic",
        "Off",
    );
    let last = automatic.last_child().unwrap();
    automatic.remove(&last);
    let sw = gtk::Switch::new();
    sw.set_valign(Align::Center);
    automatic.append(&sw);
    sources.append(&automatic);
    stack.add_named(&sources, Some("Sources"));
    let nav_for_state = nav.clone();
    stack.connect_visible_child_name_notify(move |st| {
        let selected = st.visible_child_name().unwrap_or_default();
        let mut child = nav_for_state.first_child();
        while let Some(widget) = child {
            child = widget.next_sibling();
            if let Ok(button) = widget.downcast::<Button>() {
                let active = button.label().is_some_and(|name| {
                    name == selected || (name == "Sources & settings" && selected == "Sources")
                });
                if active {
                    button.add_css_class("active");
                } else {
                    button.remove_css_class("active");
                }
            }
        }
    });
    root.append(&stack);
    let footer = label(
        "DESIGN PROTOTYPE  ·  Native GTK 4 controls  ·  No installations or settings changes",
        "design-label",
    );
    footer.add_css_class("note");
    root.append(&footer);
    window.set_child(Some(&root));
    window.present();
    let mainloop = gtk::glib::MainLoop::new(None, false);
    let l = mainloop.clone();
    window.connect_close_request(move |_| {
        l.quit();
        gtk::glib::Propagation::Proceed
    });
    if let Some(directory) = std::env::var_os("OUTPOST_MOCKUP_CAPTURE") {
        std::fs::create_dir_all(&directory).unwrap();
        let mut index = 0;
        let l = mainloop.clone();
        let window = window.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(450), move || {
            let pages = ["Installed", "Discover", "Details", "Updates", "Sources"];
            if index > 0 {
                let snapshot = gtk::Snapshot::new();
                gtk::WidgetPaintable::new(Some(&window)).snapshot(
                    &snapshot,
                    window.width() as f64,
                    window.height() as f64,
                );
                window
                    .renderer()
                    .unwrap()
                    .render_texture(snapshot.to_node().unwrap(), None)
                    .save_to_png(
                        std::path::PathBuf::from(&directory)
                            .join(format!("{}.png", pages[index - 1].to_lowercase())),
                    )
                    .unwrap();
            }
            if index == pages.len() {
                l.quit();
                return gtk::glib::ControlFlow::Break;
            }
            if index == 0 {
                stack.set_visible_child_name("Sources");
            }
            stack.set_visible_child_name(pages[index]);
            index += 1;
            gtk::glib::ControlFlow::Continue
        });
    }
    mainloop.run();
}
