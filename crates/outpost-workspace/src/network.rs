#[cfg(not(target_os = "linux"))]
use std::io;

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        collections::{BTreeMap, BTreeSet},
        ffi::CString,
        fs::{self, OpenOptions},
        io::{self, Read, Write},
        mem,
        net::Ipv4Addr,
        os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        os::unix::{
            ffi::OsStrExt,
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
            process::CommandExt,
        },
        path::{Path, PathBuf},
        process::{Command, Stdio},
        sync::{Arc, Mutex},
        thread,
    };

    use crate::clear_close_on_exec;

    pub const BROKER_SOCKET_PATH: &str = "/run/outpost/network-broker-v1.sock";
    const COMPOSITOR_COMM: &str = "outpost-composi";
    const MAX_REQUEST_BYTES: usize = 64;

    pub struct NetworkLease {
        stream: UnixStream,
        workspace: u32,
    }

    impl NetworkLease {
        pub fn authorize(workspace: u32) -> io::Result<Self> {
            validate_workspace(workspace)?;
            let mut stream = UnixStream::connect(BROKER_SOCKET_PATH)?;
            stream.write_all(format!("v1 authorize {workspace}\n").as_bytes())?;
            let mut response = [0_u8; 11];
            stream.read_exact(&mut response)?;
            if response != *b"authorized\n" {
                return Err(io::Error::other("network broker denied the launcher"));
            }
            Ok(Self { stream, workspace })
        }

        pub fn attach_namespace(&mut self) -> io::Result<()> {
            let namespace = OpenOptions::new().read(true).open("/proc/self/ns/net")?;
            send_namespace_request(&self.stream, self.workspace, namespace.as_raw_fd())?;
            let mut response = [0_u8; 6];
            self.stream.read_exact(&mut response)?;
            if response != *b"ready\n" {
                return Err(io::Error::other("network broker rejected the Workspace"));
            }
            clear_close_on_exec(self.stream.as_raw_fd())
        }

        pub fn as_raw_fd(&self) -> RawFd {
            self.stream.as_raw_fd()
        }
    }

    pub fn serve(expected_uid: u32) -> io::Result<()> {
        fs::create_dir_all("/run/outpost")?;
        cleanup_stale_networks()?;
        match fs::remove_file(BROKER_SOCKET_PATH) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let listener = UnixListener::bind(BROKER_SOCKET_PATH)?;
        fs::set_permissions(BROKER_SOCKET_PATH, fs::Permissions::from_mode(0o600))?;
        chown_socket(expected_uid)?;
        let active = Arc::new(Mutex::new(BTreeSet::new()));
        for connection in listener.incoming() {
            let connection = connection?;
            let active = Arc::clone(&active);
            thread::spawn(move || {
                if let Err(error) = handle_connection(connection, expected_uid, &active) {
                    eprintln!("outpost-network-broker: {error}");
                }
            });
        }
        Ok(())
    }

    #[derive(Default)]
    struct StaleNetwork {
        host_interface: bool,
        namespace: bool,
        table: bool,
    }

    fn cleanup_stale_networks() -> io::Result<()> {
        let mut stale = BTreeMap::<u32, StaleNetwork>::new();
        for entry in fs::read_dir("/sys/class/net")? {
            let name = entry?.file_name();
            if let Some(workspace) = parse_resource_name(name.as_bytes(), b"op", b"h") {
                stale.entry(workspace).or_default().host_interface = true;
            }
        }
        match fs::read_dir("/run/netns") {
            Ok(entries) => {
                for entry in entries {
                    let name = entry?.file_name();
                    if let Some(workspace) = parse_resource_name(name.as_bytes(), b"outpost-w", b"")
                    {
                        stale.entry(workspace).or_default().namespace = true;
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let tables = command_output("/usr/sbin/nft", &["list", "tables"])?;
        for line in tables.lines() {
            if let Some(workspace) = parse_table_line(line) {
                stale.entry(workspace).or_default().table = true;
            }
        }
        for (workspace, resources) in stale {
            cleanup_stale_network(workspace, &resources)?;
        }
        Ok(())
    }

    fn cleanup_stale_network(workspace: u32, resources: &StaleNetwork) -> io::Result<()> {
        validate_workspace(workspace)?;
        let host_interface = format!("op{workspace:04}h");
        let table = format!("outpost_w{workspace:04}");
        let namespace = PathBuf::from(format!("/run/netns/outpost-w{workspace:04}"));
        if resources.table {
            run("/usr/sbin/nft", &["delete", "table", "ip", &table])?;
        }
        if resources.host_interface {
            run("/usr/sbin/ip", &["link", "del", &host_interface])?;
        }
        if resources.namespace {
            unmount_namespace(&namespace)?;
            match fs::remove_file(namespace) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn parse_resource_name(name: &[u8], prefix: &[u8], suffix: &[u8]) -> Option<u32> {
        let digits = name.strip_prefix(prefix)?.strip_suffix(suffix)?;
        if digits.len() != 4 || !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let workspace = std::str::from_utf8(digits).ok()?.parse::<u32>().ok()?;
        (1..=4095).contains(&workspace).then_some(workspace)
    }

    fn parse_table_line(line: &str) -> Option<u32> {
        let fields = line.split_ascii_whitespace().collect::<Vec<_>>();
        let ["table", "ip", name] = fields.as_slice() else {
            return None;
        };
        parse_resource_name(name.as_bytes(), b"outpost_w", b"")
    }

    fn handle_connection(
        mut stream: UnixStream,
        _expected_uid: u32,
        active: &Mutex<BTreeSet<u32>>,
    ) -> io::Result<()> {
        let peer = peer_credentials(&stream)?;
        if peer.uid != 0 || peer.gid == u32::MAX || peer.pid <= 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "unauthorized network broker peer",
            ));
        }
        verify_launcher_ancestry(peer.pid)?;
        let workspace = receive_authorization_request(&mut stream)?;
        {
            let mut active = active
                .lock()
                .map_err(|_| io::Error::other("broker lock poisoned"))?;
            if !active.insert(workspace) {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Workspace network is already attached",
                ));
            }
        }
        let result = (|| {
            stream.write_all(b"authorized\n")?;
            let (attached_workspace, namespace) = receive_namespace_request(&stream)?;
            if attached_workspace != workspace {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "network namespace does not match the authorized Workspace",
                ));
            }
            let setup = NetworkSetup::new(workspace)?;
            setup.attach(namespace.as_raw_fd())?;
            let lease_result = (|| {
                stream.write_all(b"ready\n")?;
                let mut byte = [0_u8; 1];
                loop {
                    match stream.read(&mut byte) {
                        Ok(0) => return Ok(()),
                        Ok(_) => continue,
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        Err(error) => return Err(error),
                    }
                }
            })();
            let cleanup = setup.cleanup();
            lease_result.and(cleanup)
        })();
        active
            .lock()
            .map_err(|_| io::Error::other("broker lock poisoned"))?
            .remove(&workspace);
        result
    }

    #[derive(Clone, Copy)]
    struct PeerCredentials {
        pid: i32,
        uid: u32,
        gid: u32,
    }

    fn peer_credentials(stream: &UnixStream) -> io::Result<PeerCredentials> {
        let mut credentials: libc::ucred = unsafe { mem::zeroed() };
        let mut length = mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: credentials and length are writable and match SO_PEERCRED's ABI.
        if unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut credentials).cast(),
                &raw mut length,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(PeerCredentials {
            pid: credentials.pid,
            uid: credentials.uid,
            gid: credentials.gid,
        })
    }

    fn send_namespace_request(
        stream: &UnixStream,
        workspace: u32,
        namespace: RawFd,
    ) -> io::Result<()> {
        let request = format!("v1 attach {workspace}\n");
        send_fd(stream.as_raw_fd(), request.as_bytes(), namespace)
    }

    fn receive_authorization_request(stream: &mut UnixStream) -> io::Result<u32> {
        let request = read_request_line(stream)?;
        let fields = request.split_ascii_whitespace().collect::<Vec<_>>();
        let ["v1", "authorize", workspace] = fields.as_slice() else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid broker authorization request",
            ));
        };
        let workspace = workspace
            .parse::<u32>()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid Workspace ID"))?;
        validate_workspace(workspace)?;
        Ok(workspace)
    }

    fn read_request_line(stream: &mut UnixStream) -> io::Result<String> {
        let mut request = Vec::new();
        while request.len() < MAX_REQUEST_BYTES {
            let mut byte = [0_u8; 1];
            stream.read_exact(&mut byte)?;
            if byte[0] == b'\n' {
                return String::from_utf8(request).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "broker request is not UTF-8")
                });
            }
            request.push(byte[0]);
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "broker request exceeds the fixed limit",
        ))
    }

    fn receive_namespace_request(stream: &UnixStream) -> io::Result<(u32, OwnedFd)> {
        let (request, namespace) = receive_fd(stream.as_raw_fd())?;
        let request = std::str::from_utf8(&request).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidData, "broker request is not UTF-8")
        })?;
        let fields = request.split_ascii_whitespace().collect::<Vec<_>>();
        let ["v1", "attach", workspace] = fields.as_slice() else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid broker request",
            ));
        };
        let workspace = workspace
            .parse::<u32>()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid Workspace ID"))?;
        validate_workspace(workspace)?;
        Ok((workspace, namespace))
    }

    fn validate_workspace(workspace: u32) -> io::Result<()> {
        if (1..=4095).contains(&workspace) {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Workspace ID is outside the broker range",
            ))
        }
    }

    struct NetworkSetup {
        namespace_name: String,
        namespace_path: PathBuf,
        host_interface: String,
        peer_interface: String,
        table: String,
        host_address: String,
        guest_address: String,
        subnet: String,
        uplink: String,
        resolvers: Vec<Ipv4Addr>,
    }

    impl NetworkSetup {
        fn new(workspace: u32) -> io::Result<Self> {
            validate_workspace(workspace)?;
            let second = 200 + workspace / 256;
            let third = workspace % 256;
            Ok(Self {
                namespace_name: format!("outpost-w{workspace:04}"),
                namespace_path: PathBuf::from(format!("/run/netns/outpost-w{workspace:04}")),
                host_interface: format!("op{workspace:04}h"),
                peer_interface: format!("op{workspace:04}p"),
                table: format!("outpost_w{workspace:04}"),
                host_address: format!("10.{second}.{third}.1/30"),
                guest_address: format!("10.{second}.{third}.2/30"),
                subnet: format!("10.{second}.{third}.0/30"),
                uplink: default_uplink()?,
                resolvers: configured_resolvers()?,
            })
        }

        fn attach(&self, namespace: RawFd) -> io::Result<()> {
            fs::create_dir_all("/run/netns")?;
            OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&self.namespace_path)?;
            bind_namespace(namespace, &self.namespace_path)?;
            let result = self.configure();
            if result.is_err() {
                let _ = self.cleanup();
            }
            result
        }

        fn configure(&self) -> io::Result<()> {
            let _ = run("/usr/sbin/ip", &["link", "del", &self.host_interface]);
            let _ = run("/usr/sbin/nft", &["delete", "table", "ip", &self.table]);
            run(
                "/usr/sbin/ip",
                &[
                    "link",
                    "add",
                    &self.host_interface,
                    "type",
                    "veth",
                    "peer",
                    "name",
                    &self.peer_interface,
                ],
            )?;
            run(
                "/usr/sbin/ip",
                &[
                    "link",
                    "set",
                    &self.peer_interface,
                    "netns",
                    &self.namespace_name,
                ],
            )?;
            run(
                "/usr/sbin/ip",
                &[
                    "addr",
                    "add",
                    &self.host_address,
                    "dev",
                    &self.host_interface,
                ],
            )?;
            run("/usr/sbin/ip", &["link", "set", &self.host_interface, "up"])?;
            self.netns_ip(&["link", "set", &self.peer_interface, "name", "eth0"])?;
            self.netns_ip(&["addr", "add", &self.guest_address, "dev", "eth0"])?;
            self.netns_ip(&["link", "set", "eth0", "up"])?;
            self.netns_ip(&["link", "set", "lo", "up"])?;
            let gateway = self.host_address.trim_end_matches("/30");
            self.netns_ip(&["route", "add", "default", "via", gateway])?;
            fs::write("/proc/sys/net/ipv4/ip_forward", "1\n")?;
            self.configure_nft()
        }

        fn netns_ip(&self, arguments: &[&str]) -> io::Result<()> {
            // Only the network namespace is needed for these netlink operations.
            // `ip netns exec` also remounts /sys and /etc in a mount namespace.
            let namespace = fs::File::open(&self.namespace_path)?;
            let mut command = Command::new("/usr/sbin/ip");
            command.args(arguments).stdin(Stdio::null());
            // SAFETY: the child performs only setns before exec; the open namespace
            // descriptor remains alive until output() has spawned and waited.
            unsafe {
                command.pre_exec(move || {
                    if libc::setns(namespace.as_raw_fd(), libc::CLONE_NEWNET) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            let output = command.output()?;
            if output.status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!(
                    "Workspace ip {} failed: {}",
                    arguments.join(" "),
                    String::from_utf8_lossy(&output.stderr).trim()
                )))
            }
        }

        fn configure_nft(&self) -> io::Result<()> {
            run("/usr/sbin/nft", &["add", "table", "ip", &self.table])?;
            run(
                "/usr/sbin/nft",
                &[
                    "add",
                    "chain",
                    "ip",
                    &self.table,
                    "input",
                    "{ type filter hook input priority 0; policy accept; }",
                ],
            )?;
            run(
                "/usr/sbin/nft",
                &[
                    "add",
                    "chain",
                    "ip",
                    &self.table,
                    "forward",
                    "{ type filter hook forward priority 0; policy accept; }",
                ],
            )?;
            run(
                "/usr/sbin/nft",
                &[
                    "add",
                    "chain",
                    "ip",
                    &self.table,
                    "postrouting",
                    "{ type nat hook postrouting priority 100; policy accept; }",
                ],
            )?;
            run(
                "/usr/sbin/nft",
                &[
                    "add",
                    "rule",
                    "ip",
                    &self.table,
                    "input",
                    "iifname",
                    &self.host_interface,
                    "drop",
                ],
            )?;
            for resolver in &self.resolvers {
                let resolver = resolver.to_string();
                for protocol in ["udp", "tcp"] {
                    run(
                        "/usr/sbin/nft",
                        &[
                            "add",
                            "rule",
                            "ip",
                            &self.table,
                            "forward",
                            "iifname",
                            &self.host_interface,
                            "oifname",
                            &self.uplink,
                            "ip",
                            "daddr",
                            &resolver,
                            protocol,
                            "dport",
                            "53",
                            "accept",
                        ],
                    )?;
                }
            }
            for destination in [
                "10.0.0.0/8",
                "172.16.0.0/12",
                "192.168.0.0/16",
                "169.254.0.0/16",
                "127.0.0.0/8",
                "224.0.0.0/4",
            ] {
                run(
                    "/usr/sbin/nft",
                    &[
                        "add",
                        "rule",
                        "ip",
                        &self.table,
                        "forward",
                        "iifname",
                        &self.host_interface,
                        "ip",
                        "daddr",
                        destination,
                        "drop",
                    ],
                )?;
            }
            run(
                "/usr/sbin/nft",
                &[
                    "add",
                    "rule",
                    "ip",
                    &self.table,
                    "forward",
                    "iifname",
                    &self.host_interface,
                    "fib",
                    "daddr",
                    "type",
                    "local",
                    "drop",
                ],
            )?;
            run(
                "/usr/sbin/nft",
                &[
                    "add",
                    "rule",
                    "ip",
                    &self.table,
                    "forward",
                    "iifname",
                    &self.host_interface,
                    "oifname",
                    &self.uplink,
                    "accept",
                ],
            )?;
            run(
                "/usr/sbin/nft",
                &[
                    "add",
                    "rule",
                    "ip",
                    &self.table,
                    "forward",
                    "iifname",
                    &self.host_interface,
                    "drop",
                ],
            )?;
            run(
                "/usr/sbin/nft",
                &[
                    "add",
                    "rule",
                    "ip",
                    &self.table,
                    "postrouting",
                    "ip",
                    "saddr",
                    &self.subnet,
                    "oifname",
                    &self.uplink,
                    "masquerade",
                ],
            )
        }

        fn cleanup(&self) -> io::Result<()> {
            let mut first_error = None;
            for result in [
                run("/usr/sbin/nft", &["delete", "table", "ip", &self.table]),
                run("/usr/sbin/ip", &["link", "del", &self.host_interface]),
                unmount_namespace(&self.namespace_path),
            ] {
                if let Err(error) = result
                    && first_error.is_none()
                {
                    first_error = Some(error);
                }
            }
            match fs::remove_file(&self.namespace_path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) if first_error.is_none() => first_error = Some(error),
                Err(_) => {}
            }
            if let Some(error) = first_error {
                Err(error)
            } else {
                Ok(())
            }
        }
    }

    fn default_uplink() -> io::Result<String> {
        let routes = fs::read_to_string("/proc/net/route")?;
        routes
            .lines()
            .skip(1)
            .filter_map(|line| {
                let fields = line.split_ascii_whitespace().collect::<Vec<_>>();
                (fields.len() > 3 && fields[1] == "00000000").then(|| fields[0].to_owned())
            })
            .find(|name| {
                !name.is_empty()
                    && name.len() <= 15
                    && name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            })
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no default uplink"))
    }

    fn configured_resolvers() -> io::Result<Vec<Ipv4Addr>> {
        parse_resolvers(&fs::read_to_string("/etc/resolv.conf")?)
    }

    fn parse_resolvers(contents: &str) -> io::Result<Vec<Ipv4Addr>> {
        let mut resolvers = Vec::new();
        for line in contents.lines() {
            let fields = line.split_ascii_whitespace().collect::<Vec<_>>();
            let ["nameserver", address] = fields.as_slice() else {
                continue;
            };
            let Ok(address) = address.parse::<Ipv4Addr>() else {
                continue;
            };
            if address.is_unspecified()
                || address.is_loopback()
                || address.is_multicast()
                || address == Ipv4Addr::BROADCAST
            {
                continue;
            }
            if !resolvers.contains(&address) {
                resolvers.push(address);
            }
            if resolvers.len() == 3 {
                break;
            }
        }
        if resolvers.is_empty() {
            Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no usable IPv4 resolver is configured",
            ))
        } else {
            Ok(resolvers)
        }
    }

    fn verify_launcher_ancestry(pid: i32) -> io::Result<()> {
        let process = PathBuf::from(format!("/proc/{pid}"));
        let status = fs::read_to_string(process.join("status"))?;
        let parent = status
            .lines()
            .find_map(|line| line.strip_prefix("PPid:\t"))
            .and_then(|value| value.trim().parse::<i32>().ok())
            .filter(|value| *value > 0)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "launcher parent is invalid")
            })?;
        let parent_process = PathBuf::from(format!("/proc/{parent}"));
        let comm = fs::read_to_string(parent_process.join("comm"))?;
        if comm.trim() != COMPOSITOR_COMM || parent != session_main_pid()? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Workspace launcher is not a direct child of the Outpost session compositor",
            ));
        }
        Ok(())
    }

    fn session_main_pid() -> io::Result<i32> {
        fs::read_to_string("/run/outpost/active-session-v1")?
            .lines()
            .find_map(|line| line.strip_prefix("pid="))
            .and_then(|value| value.parse::<i32>().ok())
            .filter(|value| *value > 0)
            .ok_or_else(|| io::Error::other("Outpost session PID is not active"))
    }

    fn run(program: &str, arguments: &[&str]) -> io::Result<()> {
        command_output(program, arguments).map(drop)
    }

    fn command_output(program: &str, arguments: &[&str]) -> io::Result<String> {
        let output = Command::new(program)
            .args(arguments)
            .stdin(Stdio::null())
            .output()?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(io::Error::other(format!(
                "{} {} failed: {}",
                program,
                arguments.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            )))
        }
    }

    fn bind_namespace(namespace: RawFd, target: &Path) -> io::Result<()> {
        let source = CString::new(format!("/proc/self/fd/{namespace}"))
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid namespace fd"))?;
        let target = CString::new(target.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid netns path"))?;
        // SAFETY: source and target are live C strings and MS_BIND ignores other pointers.
        if unsafe {
            libc::mount(
                source.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                libc::MS_BIND,
                std::ptr::null(),
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn unmount_namespace(target: &Path) -> io::Result<()> {
        let target = CString::new(target.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid netns path"))?;
        // SAFETY: target is a live C string naming the broker-created bind mount.
        if unsafe { libc::umount2(target.as_ptr(), libc::MNT_DETACH) } < 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::EINVAL) {
                return Err(error);
            }
        }
        Ok(())
    }

    fn chown_socket(uid: u32) -> io::Result<()> {
        let path = CString::new(BROKER_SOCKET_PATH).expect("fixed broker path has no NUL");
        // SAFETY: path is fixed and live; gid -1 leaves group ownership unchanged.
        if unsafe { libc::chown(path.as_ptr(), uid, u32::MAX) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    #[repr(C, align(8))]
    struct ControlBuffer([u8; 64]);

    fn send_fd(socket: RawFd, payload: &[u8], descriptor: RawFd) -> io::Result<()> {
        let mut io_vector = libc::iovec {
            iov_base: payload.as_ptr().cast_mut().cast(),
            iov_len: payload.len(),
        };
        let mut control = ControlBuffer([0_u8; 64]);
        let mut message: libc::msghdr = unsafe { mem::zeroed() };
        message.msg_iov = &mut io_vector;
        message.msg_iovlen = 1;
        let control_length = unsafe { libc::CMSG_SPACE(mem::size_of::<RawFd>() as _) as usize };
        message.msg_control = control.0.as_mut_ptr().cast();
        message.msg_controllen = control_length as _;
        // SAFETY: control buffer is sized for one descriptor and lives through sendmsg.
        unsafe {
            let header = libc::CMSG_FIRSTHDR(&message);
            (*header).cmsg_level = libc::SOL_SOCKET;
            (*header).cmsg_type = libc::SCM_RIGHTS;
            (*header).cmsg_len = libc::CMSG_LEN(mem::size_of::<RawFd>() as _) as _;
            libc::CMSG_DATA(header).cast::<RawFd>().write(descriptor);
        }
        // SAFETY: message references live payload and control buffers.
        let sent = unsafe { libc::sendmsg(socket, &message, libc::MSG_NOSIGNAL) };
        if sent < 0 {
            return Err(io::Error::last_os_error());
        }
        if usize::try_from(sent).ok() != Some(payload.len()) {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "incomplete network broker request",
            ));
        }
        Ok(())
    }

    fn receive_fd(socket: RawFd) -> io::Result<(Vec<u8>, OwnedFd)> {
        let mut payload = [0_u8; MAX_REQUEST_BYTES];
        let mut control = ControlBuffer([0_u8; 64]);
        let mut io_vector = libc::iovec {
            iov_base: payload.as_mut_ptr().cast(),
            iov_len: payload.len(),
        };
        let mut message: libc::msghdr = unsafe { mem::zeroed() };
        message.msg_iov = &mut io_vector;
        message.msg_iovlen = 1;
        message.msg_control = control.0.as_mut_ptr().cast();
        message.msg_controllen = control.0.len() as _;
        // SAFETY: message references initialized writable buffers.
        let received = unsafe { libc::recvmsg(socket, &mut message, libc::MSG_CMSG_CLOEXEC) };
        if received < 0 {
            return Err(io::Error::last_os_error());
        }
        if received == 0 || message.msg_flags & (libc::MSG_TRUNC | libc::MSG_CTRUNC) != 0 {
            close_control_descriptors(&message);
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "truncated broker request",
            ));
        }
        // SAFETY: recvmsg initialized the control header in the live buffer.
        let header = unsafe { libc::CMSG_FIRSTHDR(&message) };
        if header.is_null() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "network broker request omitted its namespace descriptor",
            ));
        }
        let expected_length = unsafe { libc::CMSG_LEN(mem::size_of::<RawFd>() as _) as usize };
        let next_header = unsafe { libc::CMSG_NXTHDR(&message, header) };
        if unsafe { (*header).cmsg_level } != libc::SOL_SOCKET
            || unsafe { (*header).cmsg_type } != libc::SCM_RIGHTS
            || unsafe { (*header).cmsg_len as usize } != expected_length
            || !next_header.is_null()
        {
            close_control_descriptors(&message);
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "network broker request must contain exactly one namespace descriptor",
            ));
        }
        // SAFETY: SCM_RIGHTS contains one RawFd by the fixed protocol.
        let descriptor = unsafe { libc::CMSG_DATA(header).cast::<RawFd>().read() };
        let received = usize::try_from(received)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid broker length"))?;
        // SAFETY: SCM_RIGHTS transferred ownership of this descriptor.
        Ok((payload[..received].to_vec(), unsafe {
            OwnedFd::from_raw_fd(descriptor)
        }))
    }

    fn close_control_descriptors(message: &libc::msghdr) {
        // SAFETY: message was initialized by recvmsg and its control buffer is
        // live for this call. Every SCM_RIGHTS descriptor is newly owned here.
        unsafe {
            let mut header = libc::CMSG_FIRSTHDR(message);
            while !header.is_null() {
                if (*header).cmsg_level == libc::SOL_SOCKET
                    && (*header).cmsg_type == libc::SCM_RIGHTS
                {
                    let base = libc::CMSG_LEN(0) as usize;
                    let length = (*header).cmsg_len as usize;
                    if length >= base {
                        let count = (length - base) / mem::size_of::<RawFd>();
                        for index in 0..count {
                            libc::close(libc::CMSG_DATA(header).cast::<RawFd>().add(index).read());
                        }
                    }
                }
                header = libc::CMSG_NXTHDR(message, header);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use std::{io, net::Ipv4Addr};

        use super::{parse_resolvers, parse_resource_name, parse_table_line};

        #[test]
        fn stale_resource_names_are_exact_and_bounded() {
            assert_eq!(parse_resource_name(b"op0001h", b"op", b"h"), Some(1));
            assert_eq!(
                parse_resource_name(b"outpost-w4095", b"outpost-w", b""),
                Some(4095)
            );
            for invalid in [
                b"op0000h".as_slice(),
                b"op4096h",
                b"op001h",
                b"op0001p",
                b"xop0001h",
                b"op0001h-extra",
            ] {
                assert_eq!(parse_resource_name(invalid, b"op", b"h"), None);
            }
        }

        #[test]
        fn stale_table_lines_accept_only_fixed_outpost_ipv4_tables() {
            assert_eq!(parse_table_line("table ip outpost_w0001"), Some(1));
            assert_eq!(parse_table_line("  table ip outpost_w4095  "), Some(4095));
            for invalid in [
                "table ip outpost_w0000",
                "table ip6 outpost_w0001",
                "table inet outpost_w0001",
                "table ip outpost_w0001_extra",
                "table ip unrelated",
                "add table ip outpost_w0001",
            ] {
                assert_eq!(parse_table_line(invalid), None);
            }
        }

        #[test]
        fn resolvers_are_validated_deduplicated_and_bounded() {
            let resolvers = parse_resolvers(
                "# generated\nnameserver 10.0.2.3\nnameserver ::1\n\
                 nameserver 127.0.0.53\nnameserver 1.1.1.1\n\
                 nameserver 10.0.2.3\nnameserver 8.8.8.8\n\
                 nameserver 9.9.9.9\n",
            )
            .expect("usable resolvers");
            assert_eq!(
                resolvers,
                [
                    Ipv4Addr::new(10, 0, 2, 3),
                    Ipv4Addr::new(1, 1, 1, 1),
                    Ipv4Addr::new(8, 8, 8, 8),
                ]
            );
        }

        #[test]
        fn resolver_configuration_fails_closed_without_a_routable_ipv4_server() {
            let error = parse_resolvers("nameserver 127.0.0.53\nnameserver ::1\n")
                .expect_err("loopback-only resolvers must fail closed");
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::{BROKER_SOCKET_PATH, NetworkLease, serve};

#[cfg(not(target_os = "linux"))]
pub struct NetworkLease;

#[cfg(not(target_os = "linux"))]
impl NetworkLease {
    pub fn authorize(_workspace: u32) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Workspace networking requires Linux",
        ))
    }

    pub fn attach_namespace(&mut self) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Workspace networking requires Linux",
        ))
    }

    pub fn as_raw_fd(&self) -> std::os::fd::RawFd {
        unreachable!("non-Linux Workspace networking cannot create a lease")
    }
}

#[cfg(not(target_os = "linux"))]
pub fn serve(_expected_uid: u32) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Workspace networking requires Linux",
    ))
}
