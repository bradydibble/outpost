use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use outpost_minesweeper::model::{Game, Generation, PRESETS, Status};
use outpost_minesweeper::storage::{self, Records};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const APPLICATION_ID: &str = "org.resf.Outpost.Minesweeper";

struct View {
    window: gtk::ApplicationWindow,
    grid: gtk::Grid,
    field: gtk::Overlay,
    status: gtk::Label,
    timer: gtk::Label,
    remaining: gtk::Label,
    best: gtk::Label,
    mode: gtk::Switch,
    mode_label: gtk::Label,
    difficulty: gtk::DropDown,
    cells: RefCell<Vec<gtk::Button>>,
    focused_index: Cell<Option<usize>>,
    game: RefCell<Game>,
    preset_index: Cell<usize>,
    records: RefCell<Records>,
    state_path: std::path::PathBuf,
}

pub fn run() -> glib::ExitCode {
    let application = gtk::Application::builder()
        .application_id(APPLICATION_ID)
        .build();
    application.connect_startup(|_| install_css());
    application.connect_activate(build);
    application.run()
}

fn build(application: &gtk::Application) {
    if let Some(window) = application.active_window() {
        window.present();
        return;
    }
    let state_path = storage::state_dir().join("session.conf");
    let (game, preset_index, records) = match storage::load(&state_path) {
        Some((game, preset_index, records))
            if matches!(game.status(), Status::Ready | Status::Playing) =>
        {
            (game, preset_index, records)
        }
        Some((finished, preset_index, records)) => (
            Game::new_random(PRESETS[preset_index], finished.generation()),
            preset_index,
            records,
        ),
        None => (
            Game::new_random(PRESETS[0], Generation::LogicSolvable),
            0,
            storage::load_best(&state_path),
        ),
    };

    let initial_layout = layout_for(game.preset());
    let window = gtk::ApplicationWindow::builder()
        .application(application)
        .title("Minesweeper")
        .default_width(initial_layout.window_width)
        .default_height(initial_layout.window_height)
        .resizable(false)
        .build();
    window.add_css_class("minesweeper-window");

    let header = gtk::HeaderBar::new();
    header.set_show_title_buttons(true);
    header.set_decoration_layout(Some(":minimize,maximize,close"));
    let identity = gtk::Box::new(gtk::Orientation::Horizontal, 9);
    let mark = gtk::DrawingArea::builder()
        .width_request(18)
        .height_request(18)
        .build();
    mark.add_css_class("mine-mark");
    mark.set_draw_func(|_, context, width, height| draw_mine(context, width, height, false));
    let title = gtk::Label::new(Some("Minesweeper"));
    title.add_css_class("application-title");
    identity.append(&mark);
    identity.append(&title);
    header.set_title_widget(Some(&identity));
    window.set_titlebar(Some(&header));

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    toolbar.add_css_class("game-toolbar");
    let difficulty =
        gtk::DropDown::from_strings(&["Beginner  9×9", "Intermediate  16×16", "Expert  30×16"]);
    difficulty.set_selected(preset_index as u32);
    difficulty.set_valign(gtk::Align::Center);
    difficulty.add_css_class("difficulty-choice");
    toolbar.append(&difficulty);
    let mode_box = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    mode_box.set_valign(gtk::Align::Center);
    mode_box.add_css_class("mode-control");
    let mode_label = gtk::Label::new(Some("Logic-solvable"));
    mode_label.add_css_class("mode-label");
    let mode = gtk::Switch::new();
    mode.set_valign(gtk::Align::Center);
    mode.set_active(game.generation() == Generation::LogicSolvable);
    mode.set_tooltip_text(Some(
        "On: every field can be solved without guessing. Off: classic random layout.",
    ));
    mode_box.append(&mode_label);
    mode_box.append(&mode);
    toolbar.append(&mode_box);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    toolbar.append(&spacer);
    let restart = gtk::Button::with_label("New field");
    restart.set_valign(gtk::Align::Center);
    restart.add_css_class("restart-button");
    toolbar.append(&restart);
    root.append(&toolbar);

    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    body.add_css_class("game-body");
    let status_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    status_row.add_css_class("status-row");
    let status = gtk::Label::new(None);
    status.set_halign(gtk::Align::Start);
    status.set_hexpand(true);
    status.add_css_class("game-status");
    status_row.append(&status);
    let remaining = metric("MINES", &game.mines_remaining().max(0).to_string());
    status_row.append(&remaining.0);
    let timer = metric("TIME", &format_time(game.elapsed_secs()));
    status_row.append(&timer.0);
    body.append(&status_row);
    let frame = gtk::Frame::new(None);
    frame.add_css_class("minefield-frame");
    frame.set_halign(gtk::Align::Center);
    frame.set_valign(gtk::Align::Center);
    let grid = gtk::Grid::new();
    grid.add_css_class("minefield");
    grid.set_row_homogeneous(true);
    grid.set_column_homogeneous(true);
    grid.set_halign(gtk::Align::Center);
    grid.set_valign(gtk::Align::Center);
    let field = gtk::Overlay::new();
    field.set_child(Some(&grid));
    frame.set_child(Some(&field));
    body.append(&frame);
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    footer.add_css_class("game-footer");
    let hint = gtk::Label::new(Some("Enter reveal  ·  F flag  ·  Click a number to chord"));
    hint.set_xalign(0.0);
    hint.set_hexpand(true);
    hint.add_css_class("hint");
    footer.append(&hint);
    let best = gtk::Label::new(None);
    best.add_css_class("best-time");
    footer.append(&best);
    body.append(&footer);
    root.append(&body);
    window.set_child(Some(&root));

    let view = Rc::new(View {
        window,
        grid,
        field,
        status,
        timer: timer.1,
        remaining: remaining.1,
        best,
        mode,
        mode_label,
        difficulty,
        cells: RefCell::new(Vec::new()),
        focused_index: Cell::new(None),
        game: RefCell::new(game),
        preset_index: Cell::new(preset_index),
        records: RefCell::new(records),
        state_path,
    });
    view.rebuild_grid();
    view.refresh();
    view.persist();

    {
        let view = Rc::clone(&view);
        restart.connect_clicked(move |_| view.new_game());
    }
    {
        let choice = view.difficulty.clone();
        let view = Rc::clone(&view);
        choice.connect_selected_notify(move |choice| {
            view.preset_index.set(choice.selected() as usize);
            view.new_game();
        });
    }
    {
        let mode = view.mode.clone();
        let view = Rc::clone(&view);
        mode.connect_active_notify(move |_| view.new_game());
    }
    {
        let weak = Rc::downgrade(&view);
        glib::timeout_add_seconds_local(1, move || {
            let Some(view) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if view.game.borrow().status() != Status::Playing {
                return glib::ControlFlow::Continue;
            }
            view.game.borrow_mut().tick();
            view.timer
                .set_label(&format_time(view.game.borrow().elapsed_secs()));
            view.persist();
            glib::ControlFlow::Continue
        });
    }
    {
        let window = view.window.clone();
        let view = Rc::clone(&view);
        window.connect_close_request(move |_| {
            view.persist();
            glib::Propagation::Proceed
        });
    }
    let shortcuts = gtk::EventControllerKey::new();
    {
        let view = Rc::clone(&view);
        shortcuts.connect_key_pressed(move |_, key, _, _| match key.to_unicode() {
            Some(character @ ('1' | '2' | '3')) => {
                let index = character.to_digit(10).unwrap() - 1;
                view.difficulty.set_selected(index);
                glib::Propagation::Stop
            }
            Some('n' | 'N') => {
                view.new_game();
                glib::Propagation::Stop
            }
            Some('f' | 'F') if view.flag_focused_cell() => glib::Propagation::Stop,
            Some('l' | 'L') => {
                view.mode.set_active(!view.mode.is_active());
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
    }
    view.window.add_controller(shortcuts);
    view.window.present();
}

impl View {
    fn new_game(self: &Rc<Self>) {
        // Remove either the blast or the victory splash before rebuilding.
        if let Some(layer) = self.field.last_child().and_downcast::<gtk::DrawingArea>() {
            self.field.remove_overlay(&layer);
        }
        let generation = if self.mode.is_active() {
            Generation::LogicSolvable
        } else {
            Generation::ClassicRandom
        };
        *self.game.borrow_mut() = Game::new_random(PRESETS[self.preset_index.get()], generation);
        self.rebuild_grid();
        self.refresh();
        self.persist();
    }

    fn rebuild_grid(self: &Rc<Self>) {
        while let Some(child) = self.grid.first_child() {
            self.grid.remove(&child);
        }
        self.cells.borrow_mut().clear();
        self.focused_index.set(None);
        let preset = self.game.borrow().preset();
        let layout = layout_for(preset);
        self.window
            .set_default_size(layout.window_width, layout.window_height);
        for y in 0..preset.height {
            for x in 0..preset.width {
                let index = y * preset.width + x;
                let button = gtk::Button::new();
                button.add_css_class("mine-cell");
                button.set_size_request(layout.cell_size, layout.cell_size);
                button.set_focusable(true);
                button.set_tooltip_text(Some(&format!("Row {}, column {}", y + 1, x + 1)));
                {
                    let view = Rc::clone(self);
                    button.connect_has_focus_notify(move |button| {
                        if button.has_focus() {
                            view.focused_index.set(Some(index));
                        }
                    });
                }
                {
                    let view = Rc::clone(self);
                    button.connect_clicked(move |_| {
                        view.act_reveal(x, y);
                    });
                }
                let click = gtk::GestureClick::new();
                click.set_button(gdk::BUTTON_SECONDARY);
                // Handle secondary presses before GtkButton's own gesture can
                // claim the sequence, including repeated clicks without motion.
                click.set_propagation_phase(gtk::PropagationPhase::Capture);
                {
                    let view = Rc::clone(self);
                    click.connect_pressed(move |gesture, _, _, _| {
                        gesture.set_state(gtk::EventSequenceState::Claimed);
                        view.act_flag(x, y);
                    });
                }
                button.add_controller(click);
                let keys = gtk::EventControllerKey::new();
                {
                    let view = Rc::clone(self);
                    keys.connect_key_pressed(move |_, key, _, _| {
                        if key == gdk::Key::f || key == gdk::Key::F {
                            view.act_flag(x, y);
                            glib::Propagation::Stop
                        } else if let Some((next_x, next_y)) = keyboard_neighbor(
                            key,
                            x,
                            y,
                            view.game.borrow().preset().width,
                            view.game.borrow().preset().height,
                        ) {
                            let index = next_y * view.game.borrow().preset().width + next_x;
                            if let Some(button) = view.cells.borrow().get(index) {
                                button.grab_focus();
                            }
                            glib::Propagation::Stop
                        } else {
                            glib::Propagation::Proceed
                        }
                    });
                }
                button.add_controller(keys);
                self.grid.attach(&button, x as i32, y as i32, 1, 1);
                self.cells.borrow_mut().push(button);
            }
        }
    }

    fn act_reveal(&self, x: usize, y: usize) {
        if self.game.borrow_mut().reveal(x, y) {
            if self.game.borrow().status() == Status::Lost {
                crate::blast::play(&self.field, &self.grid, &self.game.borrow(), x, y);
            }
            self.after_action();
        }
    }
    fn act_flag(&self, x: usize, y: usize) {
        if self.game.borrow_mut().toggle_flag(x, y) {
            self.after_action();
        }
    }

    fn flag_focused_cell(&self) -> bool {
        let Some(index) = self.focused_index.get() else {
            return false;
        };
        let preset = self.game.borrow().preset();
        self.act_flag(index % preset.width, index / preset.width);
        true
    }
    fn after_action(&self) {
        let game = self.game.borrow();
        let seconds = game.elapsed_secs();
        let record =
            self.records
                .borrow_mut()
                .finish(self.preset_index.get(), game.status(), seconds);
        if game.status() == Status::Won {
            crate::victory::play(&self.field, game.preset(), format_time(seconds), record);
        }
        self.refresh();
        self.persist();
    }

    fn refresh(&self) {
        let game = self.game.borrow();
        self.mode_label.set_label(match game.generation() {
            Generation::LogicSolvable => "Logic-solvable",
            Generation::ClassicRandom => "Classic random",
        });
        self.remaining
            .set_label(&game.mines_remaining().max(0).to_string());
        self.timer.set_label(&format_time(game.elapsed_secs()));
        self.status.set_label(match game.status() {
            Status::Ready => "FIELD READY  ·  Choose an opening",
            Status::Playing => {
                if game.generation() == Generation::LogicSolvable {
                    "FIELD ACTIVE  ·  Logic-solvable"
                } else {
                    "FIELD ACTIVE  ·  Classic random"
                }
            }
            Status::Won => "FIELD CLEARED  ·  Excellent work",
            Status::Lost => "MINE TRIGGERED  ·  Try a new route",
        });
        for (index, button) in self.cells.borrow().iter().enumerate() {
            let cell = game.cells()[index];
            for class in [
                "revealed", "flagged", "mine", "n1", "n2", "n3", "n4", "n5", "n6", "n7", "n8",
            ] {
                button.remove_css_class(class);
            }
            let label = if cell.flagged && !cell.revealed {
                button.add_css_class("flagged");
                "◆".to_owned()
            } else if cell.revealed && cell.mine {
                button.add_css_class("mine");
                "✦".to_owned()
            } else if cell.revealed {
                button.add_css_class("revealed");
                if cell.adjacent == 0 {
                    String::new()
                } else {
                    button.add_css_class(&format!("n{}", cell.adjacent));
                    cell.adjacent.to_string()
                }
            } else {
                String::new()
            };
            button.set_label(&label);
            let x = index % game.preset().width;
            let y = index / game.preset().width;
            let description = if cell.flagged {
                "flagged"
            } else if !cell.revealed {
                "covered"
            } else if cell.mine {
                "mine"
            } else if cell.adjacent == 0 {
                "clear"
            } else {
                "revealed"
            };
            button.set_tooltip_text(Some(&format!(
                "Row {}, column {}: {description}{}",
                y + 1,
                x + 1,
                if cell.revealed && !cell.mine && cell.adjacent > 0 {
                    format!(", {} adjacent mines", cell.adjacent)
                } else {
                    String::new()
                }
            )));
        }
        let records = self.records.borrow();
        let index = self.preset_index.get();
        let best = records.times[index];
        self.best.set_tooltip_text(Some(&format!(
            "{}  ·  {} wins  ·  {} losses",
            game.preset().name,
            records.wins[index],
            records.losses[index]
        )));
        self.best
            .set_label(&best.map_or("BEST  —".to_owned(), |seconds| {
                format!("BEST  {}", format_time(seconds))
            }));
    }

    fn persist(&self) {
        if let Err(error) = storage::save(
            &self.state_path,
            &self.game.borrow(),
            self.preset_index.get(),
            &self.records.borrow(),
        ) {
            eprintln!("Minesweeper save: {error}");
            self.best.set_label("Save failed");
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Layout {
    cell_size: i32,
    window_width: i32,
    window_height: i32,
}

fn layout_for(preset: outpost_minesweeper::model::Preset) -> Layout {
    const FIELD_CHROME: i32 = 20;
    const WINDOW_CHROME: i32 = 180;
    let cell_size = if preset.width >= 30 {
        22
    } else if preset.width >= 16 {
        26
    } else {
        34
    };
    let cell_pitch = cell_size + 2;
    Layout {
        cell_size,
        window_width: preset.width as i32 * cell_pitch + FIELD_CHROME,
        window_height: preset.height as i32 * cell_pitch + FIELD_CHROME + WINDOW_CHROME,
    }
}

fn metric(name: &str, value: &str) -> (gtk::Box, gtk::Label) {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.add_css_class("metric");
    let heading = gtk::Label::new(Some(name));
    heading.add_css_class("metric-name");
    let value_label = gtk::Label::new(Some(value));
    value_label.add_css_class("metric-value");
    root.append(&heading);
    root.append(&value_label);
    (root, value_label)
}

fn format_time(seconds: u64) -> String {
    format!(
        "{:02}:{:02}",
        seconds.min(5999) / 60,
        seconds.min(5999) % 60
    )
}

fn keyboard_neighbor(
    key: gdk::Key,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) -> Option<(usize, usize)> {
    match key {
        gdk::Key::Left if x > 0 => Some((x - 1, y)),
        gdk::Key::Right if x + 1 < width => Some((x + 1, y)),
        gdk::Key::Up if y > 0 => Some((x, y - 1)),
        gdk::Key::Down if y + 1 < height => Some((x, y + 1)),
        _ => None,
    }
}

fn draw_mine(context: &gtk::cairo::Context, width: i32, height: i32, muted: bool) {
    let cx = f64::from(width) / 2.0;
    let cy = f64::from(height) / 2.0;
    let radius = f64::from(width.min(height)) * 0.24;
    context.set_source_rgba(0.97, 0.69, 0.28, if muted { 0.55 } else { 1.0 });
    context.set_line_width(1.6);
    for step in 0..8 {
        let angle = std::f64::consts::TAU * f64::from(step) / 8.0;
        context.move_to(
            cx + angle.cos() * radius * 1.25,
            cy + angle.sin() * radius * 1.25,
        );
        context.line_to(
            cx + angle.cos() * radius * 1.8,
            cy + angle.sin() * radius * 1.8,
        );
        let _ = context.stroke();
    }
    context.arc(cx, cy, radius, 0.0, std::f64::consts::TAU);
    let _ = context.fill();
}

fn install_css() {
    let css = format!(
        r#"
        window.minesweeper-window {{ background: {canvas}; color: {text}; font-family: Inter, Cantarell, sans-serif; }}
        headerbar {{ min-height: 40px; padding: 0 10px; background: {surface}; border-bottom: 1px solid {border}; }}
        .application-title {{ font-size: 16px; font-weight: 700; letter-spacing: .2px; }}
        .game-toolbar {{ min-height: 48px; padding: 0 8px; background: rgba(255,255,255,.025); border-bottom: 1px solid {border}; }}
        .difficulty-choice {{ min-width: 115px; min-height: 30px; font-size: 12px; }} .mode-control {{ min-width: 92px; }} .mode-label {{ color: {muted}; font-size: 11px; }}
        .game-toolbar switch {{ min-width: 32px; min-height: 18px; padding: 1px; border: 1px solid rgba(255,255,255,.18); border-radius: 11px; background: rgba(255,255,255,.11); box-shadow: none; }}
        .game-toolbar switch slider {{ min-width: 14px; min-height: 14px; margin: 0; border: none; border-radius: 8px; background: #c5beb5; box-shadow: none; }}
        .game-toolbar switch:checked {{ background: {accent}; border-color: {accent}; }} .game-toolbar switch:checked slider {{ background: #fff4e2; }}
        .metric {{ min-width: 43px; }} .metric-name {{ color: {muted}; font-size: 9px; font-weight: 800; letter-spacing: 1px; }} .metric-value {{ font-size: 15px; font-weight: 700; font-feature-settings: 'tnum'; }}
        button.restart-button {{ min-height: 32px; padding: 0 11px; border-radius: 7px; background: {accent}; color: #17130e; font-size: 12px; font-weight: 750; }}
        .game-body {{ padding: 9px 0; border-spacing: 9px; }} .status-row {{ padding: 0 8px; }} .game-status {{ color: {muted}; font-size: 11px; font-weight: 800; letter-spacing: .8px; }}
        frame.minefield-frame {{ padding: 6px; border: 1px solid {border}; border-radius: 9px; background: rgba(255,255,255,.018); box-shadow: inset 0 1px rgba(255,255,255,.025); }}
        grid.minefield {{ padding: 2px; border: 1px solid rgba(255,255,255,.14); border-radius: 7px; background: #111719; }}
        button.mine-cell {{ min-width: 18px; min-height: 18px; margin: 1px; padding: 0; border: 1px solid rgba(255,255,255,.14); border-radius: 4px; background: #293235; color: {text}; box-shadow: inset 0 1px rgba(255,255,255,.055), 0 1px 2px rgba(0,0,0,.4); font-size: 10px; font-weight: 800; }}
        button.mine-cell:hover {{ background: #354043; border-color: rgba(247,175,71,.65); }} button.mine-cell:focus-visible {{ outline: 2px solid {focus}; outline-offset: 1px; }}
        button.mine-cell.revealed {{ background: #182023; border-color: rgba(255,255,255,.075); box-shadow: none; }} button.mine-cell.flagged {{ color: {accent}; background: rgba(81,55,28,.72); }} button.mine-cell.mine {{ color: #17130e; background: #e06f5f; border-color: #ffad9f; }}
        button.mine-cell.n1 {{ color: #77b7df; }} button.mine-cell.n2 {{ color: #8fc38d; }} button.mine-cell.n3 {{ color: #f19a84; }} button.mine-cell.n4 {{ color: #b49be6; }} button.mine-cell.n5, button.mine-cell.n6, button.mine-cell.n7, button.mine-cell.n8 {{ color: #e8bd78; }}
        .game-footer {{ min-height: 26px; padding: 0 8px; }} .hint {{ color: {muted}; font-size: 11px; }} .best-time {{ color: {accent}; font-size: 11px; font-weight: 800; letter-spacing: .7px; }}
    "#,
        canvas = outpost_tokens::CANVAS.css(),
        surface = outpost_tokens::SURFACE.css(),
        text = outpost_tokens::TEXT.css(),
        muted = outpost_tokens::TEXT_MUTED.css(),
        border = outpost_tokens::BORDER.css(),
        accent = outpost_tokens::ACCENT.css(),
        focus = outpost_tokens::FOCUS.css()
    );
    let provider = gtk::CssProvider::new();
    provider.load_from_data(&css);
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("display"),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_USER + 1,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_is_bounded_and_padded() {
        assert_eq!(format_time(0), "00:00");
        assert_eq!(format_time(61), "01:01");
        assert_eq!(format_time(99999), "99:59");
    }

    #[test]
    fn keyboard_neighbors_stay_inside_the_field() {
        assert_eq!(keyboard_neighbor(gdk::Key::Right, 0, 0, 9, 9), Some((1, 0)));
        assert_eq!(keyboard_neighbor(gdk::Key::Left, 0, 0, 9, 9), None);
        assert_eq!(keyboard_neighbor(gdk::Key::Down, 8, 8, 9, 9), None);
        assert_eq!(keyboard_neighbor(gdk::Key::Up, 8, 8, 9, 9), Some((8, 7)));
    }

    #[test]
    fn layouts_compact_and_resize_for_each_preset() {
        assert_eq!(
            layout_for(PRESETS[0]),
            Layout {
                cell_size: 34,
                window_width: 344,
                window_height: 524
            }
        );
        assert_eq!(
            layout_for(PRESETS[1]),
            Layout {
                cell_size: 26,
                window_width: 468,
                window_height: 648
            }
        );
        assert_eq!(
            layout_for(PRESETS[2]),
            Layout {
                cell_size: 22,
                window_width: 740,
                window_height: 584
            }
        );
    }
}
