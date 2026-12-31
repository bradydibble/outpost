//! A single native GTK allocation path for the rail's running-window buttons.
//! Window titles never affect slot widths; focus never affects slot order.
use super::*;
use gtk::subclass::prelude::*;

// Leave launchers and status controls their natural width. This widget takes
// only the remaining space and shares it equally, up to the preferred extent.
fn slots(available: i32, count: usize, preferred: i32) -> Vec<(i32, i32)> {
    if count == 0 {
        return Vec::new();
    }
    let available = available.max(0) as i64;
    let count = count as i64;
    let gap = 4.min(available / (count * 4));
    let usable = available - gap * (count - 1);
    let total = usable.min(count * i64::from(preferred.max(1)));
    (0..count)
        .map(|index| {
            let start = total * index / count;
            let end = total * (index + 1) / count;
            ((start + gap * index) as i32, (end - start) as i32)
        })
        .collect()
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct RailStrip {
        pub horizontal: Cell<bool>,
        pub extent: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for RailStrip {
        const NAME: &'static str = "OutpostRailStrip";
        type Type = super::RailStrip;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for RailStrip {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for RailStrip {
        fn measure(&self, orientation: Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let along = (orientation == Orientation::Horizontal) == self.horizontal.get();
            let natural = if along {
                0
            } else {
                self.obj()
                    .buttons()
                    .iter()
                    .map(|b| b.measure(orientation, -1).1)
                    .max()
                    .unwrap_or(0)
            };
            (0, natural, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let horizontal = self.horizontal.get();
            let buttons = self.obj().buttons();
            let available = if horizontal { width } else { height };
            for (button, (position, extent)) in
                buttons
                    .iter()
                    .zip(slots(available, buttons.len(), self.extent.get()))
            {
                let (w, h) = if horizontal {
                    (extent, height)
                } else {
                    (width, extent)
                };
                // At extreme density even an icon's minimum exceeds its slot.
                // Scale the same native button (including GTK hit testing),
                // rather than growing the rail or dropping windows offscreen.
                let min_w = button.measure(Orientation::Horizontal, -1).0.max(1);
                let min_h = button.measure(Orientation::Vertical, min_w).0.max(1);
                let scale = (w as f32 / min_w as f32)
                    .min(h as f32 / min_h as f32)
                    .min(1.0);
                button.set_child_visible(scale > 0.0);
                if scale <= 0.0 {
                    continue;
                }
                let child_w = (w as f32 / scale).floor() as i32;
                let child_h = (h as f32 / scale).floor() as i32;
                let (x, y) = if horizontal {
                    (position, 0)
                } else {
                    (0, position)
                };
                let transform = gtk::gsk::Transform::new()
                    .translate(&gtk::graphene::Point::new(x as f32, y as f32))
                    .scale(scale, scale);
                button.allocate(child_w, child_h, -1, Some(transform));
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            for button in widget.buttons() {
                if button.is_child_visible() {
                    widget.snapshot_child(&button, snapshot);
                }
            }
        }
    }
}

glib::wrapper! {
    pub struct RailStrip(ObjectSubclass<imp::RailStrip>)
        @extends gtk::Widget,
        @implements gtk::Buildable, gtk::ConstraintTarget;
}

impl RailStrip {
    pub fn new() -> Self {
        let strip: Self = glib::Object::new();
        strip.add_css_class("outpost-running-windows");
        strip.set_overflow(gtk::Overflow::Hidden);
        strip.configure(false, 44);
        strip
    }

    pub fn configure(&self, horizontal: bool, extent: i32) {
        self.imp().horizontal.set(horizontal);
        self.imp().extent.set(extent);
        self.set_hexpand(horizontal);
        self.set_vexpand(!horizontal);
        self.queue_resize();
    }

    pub fn append(&self, button: &Button) {
        button.set_parent(self);
        self.queue_resize();
    }

    pub fn remove(&self, button: &Button) {
        button.unparent();
        self.queue_resize();
    }

    pub fn reorder_child_after(&self, button: &Button, previous: Option<&Button>) {
        button.insert_after(self, previous);
        self.queue_allocate();
    }

    pub fn buttons(&self) -> Vec<Button> {
        let mut buttons = Vec::new();
        let mut child = self.first_child();
        while let Some(widget) = child {
            child = widget.next_sibling();
            if let Ok(button) = widget.downcast::<Button>() {
                buttons.push(button);
            }
        }
        buttons
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_fit_without_title_or_focus_dependent_geometry() {
        for available in [0, 1, 43, 120, 480, 1920] {
            for count in [0, 1, 3, 12, 50, 200] {
                for preferred in [32, 44, 180] {
                    let positions = slots(available, count, preferred);
                    assert_eq!(positions.len(), count);
                    let mut end = 0;
                    for (start, width) in positions {
                        assert!(start >= end);
                        assert!(width >= 0 && width <= preferred);
                        end = start + width;
                        assert!(end <= available);
                    }
                }
            }
        }
        assert_eq!(slots(600, 3, 180), vec![(0, 180), (184, 180), (368, 180)]);
        assert_eq!(slots(200, 3, 180), vec![(0, 64), (68, 64), (136, 64)]);
    }
}
