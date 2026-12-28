//! Resolve the actual input surface within the scene-selected surface tree.
use smithay::{
    desktop::{WindowSurfaceType, utils::under_from_surface_tree},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
};

pub(super) const CLIENT_INPUT_SURFACES: WindowSurfaceType =
    WindowSurfaceType::TOPLEVEL.union(WindowSurfaceType::SUBSURFACE);

pub(super) fn target(
    root: &WlSurface,
    point: Point<f64, Logical>,
    origin: Point<f64, Logical>,
) -> Option<(WlSurface, Point<f64, Logical>)> {
    under_from_surface_tree(root, point, origin.to_i32_round(), CLIENT_INPUT_SURFACES)
        .map(|(surface, origin)| (surface, origin.to_f64()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::{
        backend::renderer::utils::on_commit_buffer_handler,
        delegate_compositor, delegate_shm,
        reexports::wayland_server::{
            Client, Display,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_buffer,
        },
        wayland::{
            buffer::BufferHandler,
            compositor::{CompositorClientState, CompositorHandler, CompositorState},
            shm::{ShmHandler, ShmState},
        },
    };
    use std::{
        fs::File,
        os::{fd::AsFd, unix::net::UnixStream},
        sync::{Arc, mpsc},
        thread,
        time::Duration,
    };
    use wayland_client::{
        Connection, Dispatch, QueueHandle, delegate_noop,
        protocol::{
            wl_buffer as client_buffer, wl_compositor, wl_region, wl_registry, wl_shm, wl_shm_pool,
            wl_subcompositor, wl_subsurface, wl_surface,
        },
    };

    #[derive(Default, Debug)]
    struct ClientState(CompositorClientState);
    impl ClientData for ClientState {
        fn initialized(&self, _: ClientId) {}
        fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
    }
    struct Server {
        compositor: CompositorState,
        shm: ShmState,
        surfaces: Vec<WlSurface>,
    }
    impl CompositorHandler for Server {
        fn compositor_state(&mut self) -> &mut CompositorState {
            &mut self.compositor
        }
        fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
            &client.get_data::<ClientState>().unwrap().0
        }
        fn new_surface(&mut self, surface: &WlSurface) {
            self.surfaces.push(surface.clone());
        }
        fn commit(&mut self, surface: &WlSurface) {
            on_commit_buffer_handler::<Self>(surface);
        }
    }
    impl BufferHandler for Server {
        fn buffer_destroyed(&mut self, _: &wl_buffer::WlBuffer) {}
    }
    impl ShmHandler for Server {
        fn shm_state(&self) -> &ShmState {
            &self.shm
        }
    }
    delegate_compositor!(Server);
    delegate_shm!(Server);

    #[derive(Default)]
    struct TestClient {
        compositor: Option<wl_compositor::WlCompositor>,
        subs: Option<wl_subcompositor::WlSubcompositor>,
        shm: Option<wl_shm::WlShm>,
    }
    impl Dispatch<wl_registry::WlRegistry, ()> for TestClient {
        fn event(
            state: &mut Self,
            registry: &wl_registry::WlRegistry,
            event: wl_registry::Event,
            _: &(),
            _: &Connection,
            qh: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global {
                name,
                interface,
                version,
            } = event
            {
                match interface.as_str() {
                    "wl_compositor" => {
                        state.compositor = Some(registry.bind(name, version.min(4), qh, ()))
                    }
                    "wl_subcompositor" => state.subs = Some(registry.bind(name, 1, qh, ())),
                    "wl_shm" => state.shm = Some(registry.bind(name, 1, qh, ())),
                    _ => {}
                }
            }
        }
    }
    delegate_noop!(TestClient: ignore wl_compositor::WlCompositor);
    delegate_noop!(TestClient: ignore wl_subcompositor::WlSubcompositor);
    delegate_noop!(TestClient: ignore wl_surface::WlSurface);
    delegate_noop!(TestClient: ignore wl_subsurface::WlSubsurface);
    delegate_noop!(TestClient: ignore wl_shm::WlShm);
    delegate_noop!(TestClient: ignore wl_shm_pool::WlShmPool);
    delegate_noop!(TestClient: ignore client_buffer::WlBuffer);
    delegate_noop!(TestClient: ignore wl_region::WlRegion);

    #[test]
    fn decoration_subsurfaces_receive_hits_in_their_own_coordinates() {
        let (server_socket, client_socket) = UnixStream::pair().unwrap();
        let (ready_tx, ready_rx) = mpsc::channel();
        let server = thread::spawn(move || {
            let mut display = Display::<Server>::new().unwrap();
            let mut handle = display.handle();
            let mut state = Server {
                compositor: CompositorState::new::<Server>(&handle),
                shm: ShmState::new::<Server>(&handle, vec![]),
                surfaces: vec![],
            };
            let _client = handle
                .insert_client(server_socket, Arc::new(ClientState::default()))
                .unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                display.dispatch_clients(&mut state).unwrap();
                display.flush_clients().unwrap();
                if ready_rx.try_recv().is_ok() {
                    break;
                }
                assert!(std::time::Instant::now() < deadline, "fixture timed out");
                thread::sleep(Duration::from_millis(1));
            }
            let root = &state.surfaces[0];
            let header = &state.surfaces[1];
            let button = &state.surfaces[2];
            let origin = (100.0, 100.0).into();
            let (hit, offset) = target(root, (475.0, 80.0).into(), origin).unwrap();
            assert_eq!(hit, *button);
            assert_eq!(offset, (460.0, 75.0).into());
            assert_eq!(Point::from((475.0, 80.0)) - offset, (15.0, 5.0).into());
            assert_eq!(
                target(root, (120.0, 80.0).into(), origin).unwrap().0,
                *header
            );
            assert_eq!(
                target(root, (120.0, 120.0).into(), origin).unwrap().0,
                *root
            );
            // The nested close button has an explicit input region narrower than its buffer.
            assert_eq!(
                target(root, (482.0, 80.0).into(), origin).unwrap().0,
                *header
            );
            assert!(target(root, (90.0, 80.0).into(), origin).is_none());
        });
        let connection = Connection::from_socket(client_socket).unwrap();
        let mut queue = connection.new_event_queue();
        let qh = queue.handle();
        connection.display().get_registry(&qh, ());
        let mut client = TestClient::default();
        queue.roundtrip(&mut client).unwrap();
        let compositor = client.compositor.as_ref().unwrap();
        let root = compositor.create_surface(&qh, ());
        let header = compositor.create_surface(&qh, ());
        let button = compositor.create_surface(&qh, ());
        let subs = client.subs.as_ref().unwrap();
        let header_sub = subs.get_subsurface(&header, &root, &qh, ());
        header_sub.set_position(0, -30);
        let button_sub = subs.get_subsurface(&button, &header, &qh, ());
        button_sub.set_position(360, 5);
        let path = std::env::temp_dir().join(format!("outpost-subsurface-{}", std::process::id()));
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        file.set_len(400 * 300 * 4).unwrap();
        let pool = client
            .shm
            .as_ref()
            .unwrap()
            .create_pool(file.as_fd(), 400 * 300 * 4, &qh, ());
        for (surface, width, height) in [(&root, 400, 300), (&header, 400, 30), (&button, 25, 20)] {
            let buffer = pool.create_buffer(
                0,
                width,
                height,
                width * 4,
                wl_shm::Format::Argb8888,
                &qh,
                (),
            );
            surface.attach(Some(&buffer), 0, 0);
        }
        let region = compositor.create_region(&qh, ());
        region.add(0, 0, 20, 20);
        button.set_input_region(Some(&region));
        button.commit();
        header.commit();
        root.commit();
        queue.roundtrip(&mut client).unwrap();
        ready_tx.send(()).unwrap();
        server.join().unwrap();
        std::fs::remove_file(path).unwrap();
    }
}
