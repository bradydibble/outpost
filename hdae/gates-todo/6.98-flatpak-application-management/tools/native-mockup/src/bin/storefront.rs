//! Review-only native GTK layouts. All package data and operations are fixtures.
use gtk::{Align, Box as Box_, Button, Label, Orientation, Stack, prelude::*};
fn col(gap: i32) -> Box_ {
    Box_::new(Orientation::Vertical, gap)
}
fn row(gap: i32) -> Box_ {
    Box_::new(Orientation::Horizontal, gap)
}
fn text(s: &str, class: &str) -> Label {
    let x = Label::new(Some(s));
    x.set_xalign(0.);
    x.set_wrap(true);
    for c in class.split_whitespace() {
        x.add_css_class(c);
    }
    x
}
fn button(s: &str, class: &str) -> Button {
    let b = Button::with_label(s);
    b.add_css_class(class);
    b.set_valign(Align::Center);
    b
}
fn space() -> Box_ {
    let s = row(0);
    s.set_hexpand(true);
    s
}
fn icon(name: &str, size: i32) -> gtk::Image {
    let path = std::env::var("OUTPOST_MOCKUP_ICONS")
        .unwrap_or_else(|_| "crates/outpost-shell/resources/icons/scalable/apps".into());
    let path = std::path::PathBuf::from(path).join(format!("{name}.svg"));
    let extra = std::env::var("OUTPOST_MOCKUP_THEME_ICONS")
        .ok()
        .map(|p| std::path::PathBuf::from(p).join(format!("{name}.svg")));
    let action = std::path::PathBuf::from("crates/outpost-shell/resources/icons/scalable/actions")
        .join(format!("{name}.svg"));
    let i = if path.exists() {
        gtk::Image::from_file(path)
    } else if action.exists() {
        gtk::Image::from_file(action)
    } else if let Some(path) = extra.filter(|p| p.exists()) {
        gtk::Image::from_file(path)
    } else {
        gtk::Image::from_icon_name(name)
    };
    i.set_pixel_size(size);
    i
}
fn goto(b: &Button, stack: &Stack, name: &'static str) {
    let s = stack.clone();
    b.connect_clicked(move |_| s.set_visible_child_name(name));
}
fn title(s: &str, sub: &str) -> Box_ {
    let t = col(5);
    t.set_hexpand(true);
    t.append(&text(s, "section"));
    t.append(&text(sub, "muted"));
    t
}
fn item(name: &str, sub: &str, ic: &str, action: &str, stack: &Stack) -> Box_ {
    let r = row(16);
    r.add_css_class("list-row");
    r.append(&icon(ic, 36));
    r.append(&title(name, sub));
    let b = button(action, "secondary");
    goto(&b, stack, "Details");
    r.append(&b);
    r
}
fn tile(name: &str, ic: &str, sub: &str, stack: &Stack) -> gtk::Overlay {
    let b = Button::new();
    b.add_css_class("app-tile");
    let c = col(10);
    c.set_halign(Align::Center);
    c.append(&icon(ic, 56));
    let l = text(name, "app-name");
    l.set_halign(Align::Center);
    c.append(&l);
    let l = text(sub, "small muted");
    l.set_halign(Align::Center);
    c.append(&l);
    b.set_child(Some(&c));
    goto(&b, stack, "Details");
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&b));
    let menu = gtk::MenuButton::new();
    menu.set_icon_name("view-more-symbolic");
    menu.set_halign(Align::End);
    menu.set_valign(Align::Start);
    menu.set_margin_end(5);
    menu.set_margin_top(5);
    menu.set_tooltip_text(Some("Application options"));
    let popover = gtk::Popover::new();
    let actions = col(4);
    let details = button("App details", "secondary");
    goto(&details, stack, "Details");
    actions.append(&details);
    actions.append(&button("Add to favorites", "secondary"));
    if name == "Maelstrom" {
        let remove = button("Remove app…", "secondary");
        let st = stack.clone();
        let pop = popover.clone();
        remove.connect_clicked(move |_| {
            pop.popdown();
            st.set_visible_child_name("Remove");
        });
        actions.append(&remove);
    }
    popover.set_child(Some(&actions));
    menu.set_popover(Some(&popover));
    overlay.add_overlay(&menu);
    overlay
}
fn artwork(path: &str, width: i32, height: i32) -> gtk::Picture {
    let pic = gtk::Picture::for_filename(path);
    pic.set_can_shrink(true);
    pic.set_keep_aspect_ratio(false);
    pic.set_size_request(width, height);
    pic
}
fn category_art(name: &str, subtitle: &str, path: &str, stack: &Stack) -> gtk::Overlay {
    let overlay = gtk::Overlay::new();
    overlay.set_overflow(gtk::Overflow::Hidden);
    overlay.add_css_class("category-art");
    overlay.set_child(Some(&artwork(path, 280, 156)));
    let content = col(5);
    content.add_css_class("art-caption");
    content.set_valign(Align::End);
    content.append(&text(name, "feature-title"));
    content.append(&text(subtitle, "small"));
    overlay.add_overlay(&content);
    let click = gtk::GestureClick::new();
    let st = stack.clone();
    click.connect_released(move |_, _, _, _| st.set_visible_child_name("Details"));
    overlay.add_controller(click);
    overlay
}
fn app_line(name: &str, desc: &str, ic: &str, stack: &Stack) -> Button {
    let b = Button::new();
    b.add_css_class("store-app");
    let r = row(14);
    r.append(&icon(ic, 44));
    let t = col(5);
    t.append(&text(name, "app-name"));
    t.append(&text(desc, "small muted"));
    r.append(&t);
    b.set_child(Some(&r));
    goto(&b, stack, "Details");
    b
}
fn main() {
    gtk::init().unwrap();
    gtk::Settings::default()
        .unwrap()
        .set_gtk_application_prefer_dark_theme(true);
    let p = outpost_tokens::workspace_palette(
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
    css.push_str(&format!(r#"
 window.experience {{ background:{}; color:{}; }}
 .experience .sheet {{padding:28px 32px 20px;}}
 .experience label {{font-size:14px;}}
 .experience .headline {{font-size:29px;font-weight:700;}}
 .experience .section {{font-size:17px;font-weight:600;}}
 .experience .app-name {{font-size:14px;font-weight:600;}}
 .experience .muted {{color:{};}}
 .experience .small {{font-size:12px;}}
 .experience button {{min-width:0;min-height:0;padding:10px 16px;border:1px solid transparent;border-radius:9px;background:transparent;box-shadow:none;font-weight:500;}}
 .experience button.secondary {{background:rgba(255,255,255,0.055);border-color:rgba(255,255,255,0.10);}}
 .experience button.primary {{background:{};color:{};font-weight:700;}}
 .experience button.nav {{padding:11px 19px;border-radius:8px 8px 0 0;border-bottom:3px solid transparent;}}
 .experience button.selected {{background:{};border-bottom-color:{};}}
 .experience button:hover {{background:rgba(255,255,255,0.1);}}
 .experience button.chip {{padding:7px 14px;}}
 .experience button.chip-selected {{background:{};}}
 .experience .search {{padding:8px 12px;min-height:30px;border-radius:10px;background:rgba(0,0,0,0.22);border:1px solid rgba(255,255,255,0.16);}}
 .experience .list-row {{padding:17px 18px;background:rgba(255,255,255,0.025);border:1px solid rgba(255,255,255,0.08);border-radius:12px;}}
 .experience .app-tile {{padding:22px 14px;background:rgba(255,255,255,0.025);border:1px solid rgba(255,255,255,0.07);border-radius:12px;}}
 .experience .notice {{padding:14px 18px;background:{};border-radius:10px;}}
 .experience .well {{padding:22px;background:rgba(255,255,255,0.035);border:1px solid rgba(255,255,255,0.08);border-radius:12px;}}
 .experience .tabs {{border-bottom:1px solid rgba(255,255,255,0.10);}}
 .experience .activity {{padding:15px 18px;background:rgba(255,255,255,0.05);border-radius:10px;}}
 .experience progressbar trough {{min-height:5px;background:rgba(255,255,255,0.1);border-radius:4px;}}
 .experience progressbar progress {{min-height:5px;background:{};border-radius:4px;}}
 "#,p.canvas.css(),p.text.css(),p.text_muted.css(),p.accent.css(),p.canvas.css(),p.accent_soft.css(),p.accent.css(),p.accent_soft.css(),p.accent_soft.css(),p.accent.css()));
    css.push_str(r#"
    .experience .sheet {padding:28px 36px 20px;}
    .experience .headline {font-size:28px;}
    .experience .section {font-size:20px;}
    .experience .feature-title {font-size:23px;font-weight:700;color:white;}
    .experience .app-tile {background:transparent;border-color:transparent;padding:17px 10px;}
    .experience .app-tile:hover {background:rgba(255,255,255,0.06);}
    .experience .app-tile image { -gtk-icon-shadow:0 5px 12px rgba(0,0,0,0.25); }
    .experience .app-name {font-size:14px;font-weight:600;}
    .experience .tabs {border-bottom:none;}
    .experience button.nav {border-radius:0;background:transparent;padding:8px 14px;}
    .experience button.selected {background:transparent;}
    .experience button.chip-selected {background:rgba(255,255,255,0.07);}
    .experience .category-art {border-radius:14px;}
    .experience .art-caption {padding:20px;background:linear-gradient(to bottom,transparent,rgba(0,0,0,0.8));color:white;}
    .experience .store-app {padding:15px 8px;background:transparent;border:none;}
    .experience .store-app:hover {background:rgba(255,255,255,0.05);}
    .experience .quiet-note {padding:10px 0;border-top:1px solid rgba(255,255,255,0.08);}
    .experience .activity {background:transparent;border-top:1px solid rgba(255,255,255,0.1);border-radius:0;padding:12px 0;}
    .experience .well {background:transparent;border:none;padding:8px 0;}
    "#);
    let provider = gtk::CssProvider::new();
    provider.load_from_data(&css);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let win = gtk::Window::builder()
        .title("Applications • proposed experience")
        .default_width(1120)
        .default_height(780)
        .decorated(false)
        .build();
    win.add_css_class("experience");
    let root = col(14);
    root.add_css_class("sheet");
    let stack = Stack::new();
    stack.set_vexpand(true);
    stack.set_hhomogeneous(false);
    stack.set_vhomogeneous(false);
    let head = row(12);
    let h = col(3);
    h.set_hexpand(true);
    h.append(&text("Applications", "headline"));
    h.append(&text("Open in Workspace 1", "muted small"));
    head.append(&h);
    let settings = button("⚙", "secondary");
    settings.set_tooltip_text(Some("Sources, installation scope and automatic updates"));
    head.append(&settings);
    let x = button("×", "secondary");
    head.append(&x);
    let w = win.clone();
    x.connect_clicked(move |_| w.close());
    root.append(&head);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Search your apps or find something new"));
    search.add_css_class("search");
    head.insert_child_after(&search, Some(&h));
    search.set_hexpand(false);
    search.set_width_request(360);
    search.set_valign(Align::Center);
    let nav = row(6);
    nav.add_css_class("tabs");
    for (id, name) in [
        ("Installed", "Your apps"),
        ("Discover", "Discover"),
        ("Updates", "Updates  ·  2"),
    ] {
        let b = button(name, "nav");
        goto(&b, &stack, id);
        nav.append(&b);
        let bb = b.clone();
        stack.connect_visible_child_name_notify(move |s| {
            let v = s.visible_child_name().unwrap_or_default();
            let active = v == id
                || (id == "Discover" && v == "Details")
                || (id == "Installed" && v == "Remove");
            if active {
                bb.add_css_class("selected")
            } else {
                bb.remove_css_class("selected")
            }
        });
    }
    nav.append(&space());
    root.append(&nav);
    // Installed launcher: compact, familiar, one click to launch in production.
    let installed = col(22);
    let filters = row(5);
    for (i, s) in ["All", "Favorites", "Work", "Create", "Games", "System"]
        .iter()
        .enumerate()
    {
        let b = button(s, "chip");
        if i == 0 {
            b.add_css_class("chip-selected");
        }
        filters.append(&b);
    }
    installed.append(&filters);
    let intro = row(8);
    intro.append(&title("All applications", "12 apps · Ready in Workspace 1"));
    installed.append(&intro);
    let grid = gtk::Grid::new();
    grid.set_hexpand(true);
    grid.set_column_homogeneous(true);
    grid.set_column_spacing(12);
    grid.set_row_spacing(12);
    for (i, (n, ic, s)) in [
        ("Browser", "outpost-browser", "Favorite"),
        ("Editor", "outpost-editor", "Favorite"),
        ("Terminal", "outpost-terminal", "Favorite"),
        ("Files", "folder-symbolic", ""),
        ("Maelstrom", "input-gaming-symbolic", "Newly installed"),
        ("Calendar", "x-office-calendar-symbolic", ""),
        ("Minesweeper", "outpost-minesweeper", ""),
        ("Solitaire", "outpost-solitaire", ""),
        ("Pinball", "outpost-pinball", ""),
        ("Settings", "preferences-system-symbolic", ""),
        ("Calculator", "accessories-calculator-symbolic", ""),
        ("Text Editor", "accessories-text-editor-symbolic", ""),
    ]
    .iter()
    .enumerate()
    {
        grid.attach(
            &tile(n, ic, s, &stack),
            (i % 6) as i32,
            (i / 6) as i32,
            1,
            1,
        );
    }
    installed.append(&grid);
    installed.append(&text(
        "Maelstrom was added to Your apps. Select it to start playing.",
        "small muted",
    ));
    stack.add_named(&installed, Some("Installed"));
    // Editorial category artwork uses bundled original Outpost images, not publisher screenshots.
    let discover = col(18);
    let welcome = row(12);
    welcome.append(&title(
        "Find your next favorite",
        "Explore applications from your enabled sources.",
    ));
    welcome.append(&button("Browse all apps  →", "secondary"));
    discover.append(&welcome);
    let art = row(16);
    art.set_homogeneous(true);
    art.append(&category_art(
        "Play something new",
        "GAMES  ·  Explore the collection",
        "design/backgrounds/orbital-frontier.png",
        &stack,
    ));
    art.append(&category_art(
        "Make something great",
        "CREATE  ·  Art, design & sound",
        "design/backgrounds/aurora-fold.png",
        &stack,
    ));
    art.append(&category_art(
        "Get into your flow",
        "WORK  ·  Tools for your day",
        "design/backgrounds/moss-circuit.png",
        &stack,
    ));
    discover.append(&art);
    let cats = row(6);
    for t in [
        "All categories",
        "Work",
        "Development",
        "Graphics",
        "Games",
        "Utilities",
    ] {
        cats.append(&button(t, "chip"));
    }
    discover.append(&cats);
    let gamehead = row(8);
    gamehead.append(&title("Games", "A little time for play"));
    gamehead.append(&button("See all  →", "chip"));
    discover.append(&gamehead);
    let apps = row(18);
    apps.set_homogeneous(true);
    apps.append(&app_line(
        "Maelstrom",
        "Arcade · Installed",
        "input-gaming-symbolic",
        &stack,
    ));
    apps.append(&app_line(
        "Minesweeper",
        "Logic · Included with Outpost",
        "outpost-minesweeper",
        &stack,
    ));
    apps.append(&app_line(
        "Solitaire",
        "Cards · Included with Outpost",
        "outpost-solitaire",
        &stack,
    ));
    discover.append(&apps);
    let workhead = row(8);
    workhead.append(&title(
        "Tools for everyday work",
        "Write, calculate and create",
    ));
    workhead.append(&button("See all  →", "chip"));
    discover.append(&workhead);
    let apps = row(18);
    apps.set_homogeneous(true);
    apps.append(&app_line(
        "Text Editor",
        "Writing · Flathub",
        "accessories-text-editor-symbolic",
        &stack,
    ));
    apps.append(&app_line(
        "Drawing",
        "Graphics · Flathub",
        "applications-graphics-symbolic",
        &stack,
    ));
    apps.append(&app_line(
        "Calculator",
        "Utilities · Flathub",
        "accessories-calculator-symbolic",
        &stack,
    ));
    discover.append(&apps);
    stack.add_named(&discover, Some("Discover"));
    // Details: fixture not an assertion about this app's actual permissions or size.
    let details = col(18);
    let back = button("‹  Discover", "secondary");
    back.set_halign(Align::Start);
    goto(&back, &stack, "Discover");
    details.append(&back);
    let hero = row(22);
    hero.append(&icon("input-gaming-symbolic", 64));
    let t = col(6);
    t.set_hexpand(true);
    t.append(&text("Maelstrom", "headline"));
    t.append(&text("High Quality Asteroids Clone", "muted"));
    t.append(&text(
        "Games  ·  Flathub  ·  org.libsdl.Maelstrom",
        "small muted",
    ));
    hero.append(&t);
    let b = button("Install", "primary");
    hero.append(&b);
    details.append(&hero);
    let body = row(18);
    let about = col(16);
    about.add_css_class("well");
    about.set_hexpand(true);
    about.append(&text("About this app", "section"));
    about.append(&text(
        "Pilot your ship through an asteroid field in this arcade space game.",
        "body",
    ));
    about.append(&text("Installation", "section"));
    about.append(&text(
        "For your account\nAvailable across your Workspaces. Opens in the Workspace you choose.",
        "muted",
    ));
    about.append(&text("Your app data", "section"));
    about.append(&text(
        "Isolated Workspaces keep separate app data. Removing the app keeps that data by default.",
        "muted",
    ));
    body.append(&about);
    let access = col(13);
    access.set_width_request(300);
    access.add_css_class("well");
    access.append(&text("Before you install", "section"));
    access.append(&text("Download and disk space", "app-name"));
    access.append(&text("24 MB download · 130 MB on disk​", "muted"));
    access.append(&text("Access requested", "app-name"));
    access.append(&text(
        "Network access\nSound playback\nGame controllers",
        "muted",
    ));
    access.append(&button("Full permissions", "secondary"));
    access.append(&text("Illustrative size and permissions", "small muted"));
    body.append(&access);
    details.append(&body);
    stack.add_named(&details, Some("Details"));
    let updates = col(14);
    let r = row(12);
    r.append(&title(
        "2 updates available",
        "Review what changes, then update when it suits you.",
    ));
    r.append(&button("Update all", "primary"));
    updates.append(&r);
    updates.append(&item(
        "Text Editor",
        "Ready to update · View release notes",
        "accessories-text-editor-symbolic",
        "Update",
        &stack,
    ));
    updates.append(&item(
        "Maelstrom",
        "Running · Update will wait until you close it",
        "input-gaming-symbolic",
        "When closed",
        &stack,
    ));
    let notice = col(7);
    notice.add_css_class("notice");
    notice.append(&text("Keep working", "section"));
    notice.append(&text(
        "Running apps stay open. Updates requesting more access pause for your review.",
        "body",
    ));
    updates.append(&notice);
    updates.append(&text(
        "Automatic updates are off · Change in Software settings",
        "small muted",
    ));
    stack.add_named(&updates, Some("Updates"));
    let remove = col(18);
    remove.set_valign(Align::Center);
    remove.set_halign(Align::Center);
    remove.set_width_request(580);
    remove.add_css_class("well");
    remove.append(&icon("input-gaming-symbolic", 48));
    remove.append(&text("Remove Maelstrom?", "headline"));
    remove.append(&text("This removes the app from your account and makes it unavailable in Workspaces that use this installation.","body"));
    let keep = col(7);
    keep.add_css_class("notice");
    keep.append(&text("Your saved data will be kept", "section"));
    keep.append(&text(
        "Reinstall later to use it again. No Workspace data will be deleted.",
        "body",
    ));
    remove.append(&keep);
    let a = row(10);
    a.append(&space());
    let cancel = button("Cancel", "secondary");
    goto(&cancel, &stack, "Installed");
    a.append(&cancel);
    a.append(&button("Remove app", "primary"));
    remove.append(&a);
    stack.add_named(&remove, Some("Remove"));
    let scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&stack)
        .build();
    root.append(&scroll);
    let activity = row(14);
    activity.add_css_class("activity");
    activity.append(&icon("folder-download-symbolic", 24));
    let status = col(7);
    status.set_hexpand(true);
    status.append(&text("Text Editor · Downloading 42%", "app-name"));
    let progress = gtk::ProgressBar::new();
    progress.set_fraction(0.42);
    status.append(&progress);
    status.append(&text(
        "You can keep browsing. View activity for details or cancellation.",
        "small muted",
    ));
    activity.append(&status);
    activity.append(&button("View activity", "secondary"));
    activity.set_visible(false);
    root.append(&activity);
    root.append(&text(
        "VISUAL PROPOSAL  ·  Illustrative catalog  ·  Category artwork from Outpost",
        "small muted",
    ));
    win.set_child(Some(&root));
    let mainloop = gtk::glib::MainLoop::new(None, false);
    let l = mainloop.clone();
    win.connect_close_request(move |_| {
        l.quit();
        gtk::glib::Propagation::Proceed
    });
    win.present();
    if let Some(dir) = std::env::var_os("OUTPOST_MOCKUP_CAPTURE") {
        std::fs::create_dir_all(&dir).unwrap();
        let mut index = 0;
        let l = mainloop.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(600), move || {
            let pages = ["Installed", "Discover"];
            if index > 0 {
                let snap = gtk::Snapshot::new();
                gtk::WidgetPaintable::new(Some(&win)).snapshot(
                    &snap,
                    win.width() as f64,
                    win.height() as f64,
                );
                win.renderer()
                    .unwrap()
                    .render_texture(snap.to_node().unwrap(), None)
                    .save_to_png(
                        std::path::PathBuf::from(&dir)
                            .join(format!("{}.png", pages[index - 1].to_lowercase())),
                    )
                    .unwrap();
            }
            if index == pages.len() {
                l.quit();
                return gtk::glib::ControlFlow::Break;
            }
            stack.set_visible_child_name(pages[index]);
            activity.set_visible(false);
            index += 1;
            gtk::glib::ControlFlow::Continue
        });
    }
    mainloop.run();
}
