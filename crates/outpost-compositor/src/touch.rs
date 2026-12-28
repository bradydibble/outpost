//! Native touch delivery. Hardware slots are device-local; Wayland IDs are seat-wide.
use super::*;
use smithay::input::touch::{DownEvent, MotionEvent, UpEvent};

#[derive(Clone)]
enum Route {
    Ignored,
    Drag {
        surface: WlSurface,
    },
    Surface {
        surface: WlSurface,
        origin: Point<f64, Logical>,
        offset: Point<f64, Logical>,
    },
    Tap {
        start: Point<f64, Logical>,
        moved: bool,
        /// The notification under the finger when it came down.
        notification: Option<u64>,
    },
}

#[derive(Clone)]
pub(super) struct Contact {
    pub(super) id: u32,
    route: Route,
    location: Point<f64, Logical>,
    time: u32,
    serial: Option<Serial>,
}

#[derive(Default)]
pub(super) struct Contacts {
    pub entries: HashMap<(String, i32), Contact>,
    next_id: u32,
}

impl Contacts {
    fn insert(&mut self, key: (String, i32)) -> u32 {
        // Reuse only IDs absent from the live seat, including across devices.
        while self.entries.values().any(|c| c.id == self.next_id) {
            self.next_id = self.next_id.wrapping_add(1) & i32::MAX as u32;
        }
        let id = self.next_id;
        self.entries.insert(
            key,
            Contact {
                id,
                route: Route::Ignored,
                location: (0.0, 0.0).into(),
                time: 0,
                serial: None,
            },
        );
        id
    }

    fn cancel(&mut self) {
        for contact in self.entries.values_mut() {
            contact.route = Route::Ignored;
        }
    }

    fn suppress_taps(&mut self) {
        for contact in self.entries.values_mut() {
            if let Route::Tap { moved, .. } = &mut contact.route {
                *moved = true;
            }
        }
    }

    pub(super) fn dragging(&self) -> bool {
        self.entries
            .values()
            .any(|c| matches!(c.route, Route::Drag { .. }))
    }

    fn blocked(&self) -> bool {
        self.entries
            .values()
            .any(|c| matches!(c.route, Route::Ignored | Route::Tap { .. }))
    }
}

fn client_allowed<T: Eq>(locked: bool, locker: Option<&T>, target: Option<&T>) -> bool {
    !locked
        || locker
            .zip(target)
            .is_some_and(|(locker, target)| locker == target)
}

// Re-arm each live slot before cancellation, including slots already framed.
fn cancel_stream<D: SeatHandler + 'static>(
    touch: &smithay::input::touch::TouchHandle<D>,
    data: &mut D,
    pending: Vec<(D::TouchFocus, Point<f64, Logical>, MotionEvent)>,
) {
    for (surface, origin, event) in pending {
        touch.motion(data, Some((surface, origin)), &event);
    }
    touch.cancel(data);
}

impl State {
    pub(super) fn cancel_touch(&mut self) {
        self.gestures.cancel();
        if self.touch.entries.is_empty() {
            return;
        }
        // Smithay 0.7 cancel skips slots whose last frame was already sent.
        // Re-submit their last position (zero movement) so every live slot is
        // pending before cancel. No synthetic up/click and no upstream patch.
        let pending: Vec<_> = self
            .touch
            .entries
            .values()
            .filter_map(|c| {
                if let Route::Surface {
                    surface,
                    origin,
                    offset,
                } = &c.route
                {
                    Some((
                        surface.clone(),
                        *origin,
                        MotionEvent {
                            slot: Some(c.id).into(),
                            location: c.location + *offset,
                            time: c.time,
                        },
                    ))
                } else {
                    None
                }
            })
            .collect();
        if let Some(touch) = self.seat.get_touch() {
            cancel_stream(&touch, self, pending);
        }
        if self
            .touch
            .entries
            .values()
            .any(|c| matches!(c.route, Route::Drag { .. }))
        {
            self.interactive_action = None;
            self.clear_snap_preview();
        }
        // Retain physical contacts until up: a wake/lock gesture must not turn
        // into a fresh application gesture halfway through its lifetime.
        self.touch.cancel();
    }

    pub(super) fn cancel_touch_surface(&mut self, surface: &WlSurface) {
        if self.touch.entries.values().any(
            |c| matches!(&c.route, Route::Surface { surface: target, .. } | Route::Drag { surface: target } if target == surface),
        ) {
            self.cancel_touch();
        }
    }

    pub(super) fn begin_touch_interaction(
        &mut self,
        surface: &ToplevelSurface,
        serial: Serial,
        edges: Option<xdg_toplevel::ResizeEdge>,
    ) -> bool {
        let contact = self.touch.entries.iter().find_map(|(key, contact)| {
            (contact.serial == Some(serial) && matches!(&contact.route, Route::Surface { surface: target, .. } if Self::root_surface(target) == *surface.wl_surface()))
                .then(|| (key.clone(), contact.location))
        });
        let Some((key, location)) = contact else {
            return false;
        };
        let previous_pointer = self.pointer_location;
        let previous_serial = self.pressed_serial;
        self.pointer_location = location;
        self.pressed_serial = Some(serial);
        match edges {
            Some(edges) => self.begin_pointer_resize(surface, serial, edges),
            None => self.begin_pointer_move(surface, serial),
        }
        self.pointer_location = previous_pointer;
        self.pressed_serial = previous_serial;
        if self.interactive_action.is_some() {
            self.cancel_touch();
            if let Some(contact) = self.touch.entries.get_mut(&key) {
                contact.route = Route::Drag {
                    surface: surface.wl_surface().clone(),
                };
            }
        }
        true
    }

    pub(super) fn process_touch_input(
        &mut self,
        event: &InputEvent<LibinputInputBackend>,
        deliver: bool,
    ) -> bool {
        match event {
            InputEvent::TouchDown { event } => {
                let key = (event.device().sysname().to_owned(), i32::from(event.slot()));
                let duplicate = self.touch.entries.contains_key(&key);
                if duplicate {
                    self.cancel_touch();
                    if let Some(old) = self.touch.entries.remove(&key) {
                        self.idle_runtime.held(2, old.id, false);
                    }
                }
                self.touch.suppress_taps();
                let blocked = duplicate || self.touch.blocked() || self.touch.dragging();
                let id = self.touch.insert(key.clone());
                self.idle_runtime.held(2, id, true);
                if !deliver || blocked || self.view_transition.is_some() {
                    self.cancel_touch();
                    return true;
                }
                let location = event.position_transformed(self.output.size.to_logical(1));
                let serial = SERIAL_COUNTER.next_serial();
                let contact = self.touch.entries.get_mut(&key).unwrap();
                contact.location = location;
                contact.time = event.time_msec();
                contact.serial = Some(serial);
                // Smithay keeps the whole multi-contact sequence on the first
                // surface. Keep our bookkeeping and keyboard focus consistent.
                let inherited = self.touch.entries.values().find_map(|c| {
                    if let Route::Surface {
                        surface,
                        origin,
                        offset,
                    } = &c.route
                    {
                        Some((surface.clone(), *origin, *offset))
                    } else {
                        None
                    }
                });
                let compositor_control = self.notification_at(location).is_some()
                    || self.overview_context_menu.is_some()
                    || self.workspace_close_confirmation.is_some();
                let native = (!compositor_control)
                    .then(|| self.native_target_at(location))
                    .flatten();
                let workspace = if !compositor_control
                    && native.is_none()
                    && !self.native_shell_visible()
                    && workspace_pointer_routing_enabled(self.view_mode)
                {
                    self.view_target_at(location)
                } else {
                    None
                };
                let target = inherited
                    .as_ref()
                    .map(|(surface, origin, offset)| (surface.clone(), *origin, location + *offset))
                    .or_else(|| {
                        native
                            .clone()
                            .map(|(surface, origin)| (surface, origin, location))
                            .or_else(|| {
                                workspace.as_ref().map(|target| {
                                    (
                                        target.surface.clone(),
                                        target.surface_origin,
                                        target.workspace_point,
                                    )
                                })
                            })
                    });
                if inherited.is_none() && native.is_none() && self.session_lock.is_none() {
                    let surface = target.as_ref().map(|(surface, _, _)| surface);
                    let overlay = surface.is_some_and(|s| {
                        self.popups
                            .iter()
                            .any(|p| p.role == PopupRole::Overlay && p.surface == *s)
                    });
                    if should_dismiss_overlay_popups(self.direct_surface_role(surface), overlay) {
                        self.dismiss_overlay_popups_outside_target(surface);
                    }
                }
                if let Some((surface, origin, point)) = target {
                    // During locker startup the underlying scene still exists.
                    // Only the authenticated locker client may receive input.
                    if !client_allowed(
                        self.session_lock.is_some(),
                        self.lock_client.as_ref(),
                        self.display_handle
                            .get_client(surface.id())
                            .ok()
                            .as_ref()
                            .map(|client| client.id())
                            .as_ref(),
                    ) {
                        return true;
                    }
                    if inherited.is_none() && native.is_some() {
                        self.focus_native_shell();
                    } else if inherited.is_none()
                        && let Some(target) = workspace
                    {
                        let workspace = target.workspace;
                        if let Some(window) = input_window(target.scene) {
                            let _ = self.workspace_models[workspace].click_window(window);
                            self.damage_workspace(workspace, false);
                        }
                        self.focus_input_target(&target, serial);
                    }
                    self.touch.entries.get_mut(&key).unwrap().route = Route::Surface {
                        surface: surface.clone(),
                        origin,
                        offset: point - location,
                    };
                    if let Some(touch) = self.seat.get_touch() {
                        touch.down(
                            self,
                            Some((surface, origin)),
                            &DownEvent {
                                slot: Some(id).into(),
                                location: point,
                                serial,
                                time: event.time_msec(),
                            },
                        );
                    }
                } else if self.touch.entries.len() == 1
                    && self.session_lock.is_none()
                    && !self.greeter_mode
                    && (!self.native_modal_visible() || self.notification_at(location).is_some())
                {
                    self.touch.entries.get_mut(&key).unwrap().route = Route::Tap {
                        start: location,
                        moved: false,
                        notification: self.notification_id_at(location),
                    };
                }
            }
            InputEvent::TouchMotion { event } => {
                if !deliver {
                    self.cancel_touch();
                    return true;
                }
                let key = (event.device().sysname().to_owned(), i32::from(event.slot()));
                let location = event.position_transformed(self.output.size.to_logical(1));
                let Some(contact) = self.touch.entries.get_mut(&key) else {
                    return true;
                };
                contact.location = location;
                contact.time = event.time_msec();
                match &mut contact.route {
                    Route::Tap { start, moved, .. } => {
                        *moved |= (location.x - start.x).hypot(location.y - start.y) > 12.0;
                    }
                    Route::Surface {
                        surface,
                        origin,
                        offset,
                    } => {
                        let (surface, origin, offset, id) =
                            (surface.clone(), *origin, *offset, contact.id);
                        if let Some(touch) = self.seat.get_touch() {
                            touch.motion(
                                self,
                                Some((surface, origin)),
                                &MotionEvent {
                                    slot: Some(id).into(),
                                    location: location + offset,
                                    time: event.time_msec(),
                                },
                            );
                        }
                    }
                    Route::Drag { .. } => {
                        let previous = self.pointer_location;
                        self.pointer_location = location;
                        self.update_interactive_action();
                        self.pointer_location = previous;
                    }
                    Route::Ignored => {}
                }
            }
            InputEvent::TouchUp { event } => {
                if !deliver {
                    self.cancel_touch();
                }
                let key = (event.device().sysname().to_owned(), i32::from(event.slot()));
                let Some(contact) = self.touch.entries.remove(&key) else {
                    return true;
                };
                self.idle_runtime.held(2, contact.id, false);
                match contact.route {
                    Route::Drag { .. } => {
                        let previous = self.pointer_location;
                        self.pointer_location = contact.location;
                        self.update_interactive_action();
                        self.finish_interactive_action();
                        self.interactive_action = None;
                        self.clear_snap_preview();
                        self.pointer_location = previous;
                    }
                    Route::Surface { .. } => {
                        if let Some(touch) = self.seat.get_touch() {
                            touch.up(
                                self,
                                &UpEvent {
                                    slot: Some(contact.id).into(),
                                    serial: SERIAL_COUNTER.next_serial(),
                                    time: event.time_msec(),
                                },
                            );
                        }
                    }
                    Route::Tap {
                        start,
                        moved: false,
                        notification,
                    } if self.touch.entries.is_empty()
                        // A notification that came, went or moved under the
                        // finger, or that the finger left, leaves nothing to tap.
                        && [start, contact.location]
                            .iter()
                            .all(|at| self.notification_id_at(*at) == notification) =>
                    {
                        // Only compositor-owned regions reach this path. Native
                        // clients receive wl_touch exclusively, never two clicks.
                        let previous = self.pointer_location;
                        self.pointer_location = start;
                        if notification.is_some() {
                            // Not as a button: a mouse button may be down meanwhile.
                            self.activate_notification_at_pointer(0x110);
                        } else if self.native_target_at(start).is_none()
                            && (self.view_mode == ViewMode::Overview
                                || self.view_target_at(start).is_none())
                        {
                            // The tap is a click of its own. A mouse button that is
                            // down stays with the notification or panel it went down on.
                            let on_notification = std::mem::take(&mut self.notification_buttons);
                            let on_panel = std::mem::take(&mut self.native_shell.pointer_buttons);
                            self.process_pointer_button(
                                0x110,
                                ButtonState::Pressed,
                                event.time_msec(),
                            );
                            self.process_pointer_button(
                                0x110,
                                ButtonState::Released,
                                event.time_msec(),
                            );
                            self.notification_buttons = on_notification;
                            self.native_shell.pointer_buttons = on_panel;
                        }
                        self.pointer_location = previous;
                        self.send_pointer_motion(event.time_msec());
                    }
                    _ => {}
                }
            }
            InputEvent::TouchFrame { .. } => {
                if !deliver {
                    self.cancel_touch();
                }
                if let Some(touch) = self.seat.get_touch() {
                    touch.frame(self);
                }
            }
            InputEvent::TouchCancel { event } => {
                self.cancel_touch();
                let device = event.device().sysname().to_owned();
                self.touch.entries.retain(|(name, _), contact| {
                    if *name == device {
                        self.idle_runtime.held(2, contact.id, false);
                        false
                    } else {
                        true
                    }
                });
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::{
        input::touch::{OrientationEvent, ShapeEvent, TouchTarget},
        utils::IsAlive,
    };

    #[derive(Clone, Debug, PartialEq)]
    struct Probe(u32);
    impl IsAlive for Probe {
        fn alive(&self) -> bool {
            true
        }
    }

    #[derive(Debug, PartialEq)]
    enum Received {
        Down(u32, i32, f64, f64),
        Motion(u32, i32, f64, f64),
        Up(u32, i32),
        Frame(u32),
        Cancel(u32),
    }
    struct TestSeat {
        seats: SeatState<Self>,
        received: Vec<Received>,
    }
    impl SeatHandler for TestSeat {
        type KeyboardFocus = WlSurface;
        type PointerFocus = WlSurface;
        type TouchFocus = Probe;
        fn seat_state(&mut self) -> &mut SeatState<Self> {
            &mut self.seats
        }
    }
    impl TouchTarget<TestSeat> for Probe {
        fn down(&self, _: &Seat<TestSeat>, data: &mut TestSeat, e: &DownEvent, _: Serial) {
            data.received.push(Received::Down(
                self.0,
                e.slot.into(),
                e.location.x,
                e.location.y,
            ));
        }
        fn up(&self, _: &Seat<TestSeat>, data: &mut TestSeat, e: &UpEvent, _: Serial) {
            data.received.push(Received::Up(self.0, e.slot.into()));
        }
        fn motion(&self, _: &Seat<TestSeat>, data: &mut TestSeat, e: &MotionEvent, _: Serial) {
            data.received.push(Received::Motion(
                self.0,
                e.slot.into(),
                e.location.x,
                e.location.y,
            ));
        }
        fn frame(&self, _: &Seat<TestSeat>, data: &mut TestSeat, _: Serial) {
            data.received.push(Received::Frame(self.0));
        }
        fn cancel(&self, _: &Seat<TestSeat>, data: &mut TestSeat, _: Serial) {
            data.received.push(Received::Cancel(self.0));
        }
        fn shape(&self, _: &Seat<TestSeat>, _: &mut TestSeat, _: &ShapeEvent, _: Serial) {}
        fn orientation(
            &self,
            _: &Seat<TestSeat>,
            _: &mut TestSeat,
            _: &OrientationEvent,
            _: Serial,
        ) {
        }
    }

    #[test]
    fn native_touch_preserves_contact_focus_local_coordinates_and_frames() {
        let mut data = TestSeat {
            seats: SeatState::new(),
            received: vec![],
        };
        let mut seat = data.seats.new_seat("test");
        let touch = seat.add_touch();
        let serial = SERIAL_COUNTER.next_serial();
        touch.down(
            &mut data,
            Some((Probe(1), (100.0, 60.0).into())),
            &DownEvent {
                slot: Some(0).into(),
                location: (140.0, 90.0).into(),
                serial,
                time: 1,
            },
        );
        touch.down(
            &mut data,
            Some((Probe(2), (300.0, 60.0).into())),
            &DownEvent {
                slot: Some(1).into(),
                location: (340.0, 90.0).into(),
                serial,
                time: 1,
            },
        );
        touch.frame(&mut data);
        // The native grab holds every finger on the first surface until all lift.
        // Crossing another surface never transfers an existing contact.
        touch.motion(
            &mut data,
            Some((Probe(2), (300.0, 60.0).into())),
            &MotionEvent {
                slot: Some(0).into(),
                location: (350.0, 100.0).into(),
                time: 2,
            },
        );
        touch.up(
            &mut data,
            &UpEvent {
                slot: Some(0).into(),
                serial,
                time: 3,
            },
        );
        touch.frame(&mut data);
        assert!(data.received.contains(&Received::Down(1, 0, 40.0, 30.0)));
        assert!(data.received.contains(&Received::Down(1, 1, 240.0, 30.0)));
        assert!(data.received.contains(&Received::Motion(1, 0, 250.0, 40.0)));
        assert!(data.received.contains(&Received::Up(1, 0)));
        assert!(data.received.contains(&Received::Frame(1)));
        assert!(
            !data
                .received
                .iter()
                .any(|e| matches!(e, Received::Motion(2, 0, _, _)))
        );
    }

    #[test]
    fn cancellation_after_a_completed_frame_reaches_client_without_a_click() {
        let mut data = TestSeat {
            seats: SeatState::new(),
            received: vec![],
        };
        let mut seat = data.seats.new_seat("test");
        let touch = seat.add_touch();
        touch.down(
            &mut data,
            Some((Probe(1), (10.0, 20.0).into())),
            &DownEvent {
                slot: Some(0).into(),
                location: (40.0, 50.0).into(),
                serial: SERIAL_COUNTER.next_serial(),
                time: 1,
            },
        );
        touch.frame(&mut data);
        let event = MotionEvent {
            slot: Some(0).into(),
            location: (40.0, 50.0).into(),
            time: 2,
        };
        cancel_stream(
            &touch,
            &mut data,
            vec![(Probe(1), (10.0, 20.0).into(), event)],
        );
        assert!(data.received.contains(&Received::Cancel(1)));
        let count = data.received.len();
        touch.motion(
            &mut data,
            Some((Probe(2), (0.0, 0.0).into())),
            &MotionEvent {
                slot: Some(0).into(),
                location: (99.0, 99.0).into(),
                time: 3,
            },
        );
        touch.up(
            &mut data,
            &UpEvent {
                slot: Some(0).into(),
                serial: SERIAL_COUNTER.next_serial(),
                time: 4,
            },
        );
        touch.frame(&mut data);
        assert_eq!(data.received.len(), count);
        assert!(
            !data
                .received
                .iter()
                .any(|e| matches!(e, Received::Up(_, _)))
        );
    }

    #[test]
    fn cancellation_retains_physical_contacts_and_disarms_overview_taps() {
        let mut contacts = Contacts::default();
        let key = ("touch".into(), 0);
        let id = contacts.insert(key.clone());
        contacts.entries.get_mut(&key).unwrap().route = Route::Tap {
            start: (1.0, 2.0).into(),
            moved: false,
            notification: None,
        };
        contacts.suppress_taps();
        assert!(matches!(
            contacts.entries[&key].route,
            Route::Tap { moved: true, .. }
        ));
        contacts.cancel();
        assert_eq!(contacts.entries[&key].id, id);
        assert!(matches!(contacts.entries[&key].route, Route::Ignored));
        assert!(contacts.blocked());
    }

    #[test]
    fn locked_touch_rejects_apps_and_missing_locker_or_target() {
        assert!(client_allowed(false, None, Some(&"app")));
        assert!(client_allowed(true, Some(&"locker"), Some(&"locker")));
        assert!(!client_allowed(true, Some(&"locker"), Some(&"app")));
        assert!(!client_allowed(true, None, Some(&"app")));
        assert!(!client_allowed::<&str>(true, None, None));
        assert!(!client_allowed(true, Some(&"locker"), None));
    }

    #[test]
    fn device_slots_have_distinct_live_seat_ids() {
        let mut contacts = Contacts::default();
        let a = contacts.insert(("touch-a".into(), 0));
        let b = contacts.insert(("touch-b".into(), 0));
        let c = contacts.insert(("touch-a".into(), 1));
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(b, c);
        contacts.entries.remove(&("touch-a".into(), 0));
        let next = contacts.insert(("touch-a".into(), 0));
        assert_ne!(next, b);
        assert_ne!(next, c);
    }

    #[test]
    fn consumed_contacts_block_new_delivery_until_all_released() {
        let mut contacts = Contacts::default();
        contacts.insert(("touch".into(), 0));
        assert!(contacts.blocked());
        contacts.insert(("touch".into(), 1));
        contacts.entries.remove(&("touch".into(), 0));
        assert!(contacts.blocked());
        contacts.entries.remove(&("touch".into(), 1));
        assert!(!contacts.blocked());
    }
}
