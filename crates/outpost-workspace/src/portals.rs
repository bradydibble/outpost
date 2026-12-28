//! Workspace-owned desktop services. Mount preparation precedes application
//! privilege finalization; graphical backends use the application restrictions.
use crate::isolation::IsolationPlan;
use std::{io, process::Command};

pub const PRIVATE_FLATPAK_DIR: &str = "/run/outpost/flatpak";

pub const SERVICE_PIDS_ENV: &str = "OUTPOST_WORKSPACE_PORTAL_PIDS";

pub fn uses_host_portal(policy: &outpost_platform::SealedWorkspacePolicy) -> bool {
    policy.profile() == outpost_platform::WorkspaceProfile::HostAccess
        && policy.capability_allowed(outpost_platform::WorkspaceCapability::PersistentStorage)
}

#[test]
fn only_persistent_host_access_can_own_the_host_portal() {
    use outpost_platform::{WorkspaceCapability, WorkspaceId, WorkspacePolicy, WorkspaceProfile};
    for profile in WorkspaceProfile::ALL {
        let policy = WorkspacePolicy::new(WorkspaceId::new(1).unwrap()).with_profile(profile);
        assert_eq!(
            uses_host_portal(&policy.seal().unwrap()),
            profile == WorkspaceProfile::HostAccess
        );
    }
    let policy = WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
        .with_capability_disabled(WorkspaceCapability::PersistentStorage)
        .seal()
        .unwrap();
    assert!(!uses_host_portal(&policy));
}

pub fn parse_service_pids(value: &str) -> io::Result<Vec<u32>> {
    if value.is_empty() {
        return Ok(Vec::new());
    }
    let pids: Vec<u32> = value
        .split(',')
        .map(|v| {
            v.parse::<u32>()
                .ok()
                .filter(|pid| *pid > 1 && *pid <= i32::MAX as u32)
                .ok_or_else(|| io::Error::other("invalid Workspace portal PID"))
        })
        .collect::<io::Result<_>>()?;
    if pids.len() > 6 || pids.iter().enumerate().any(|(i, p)| pids[..i].contains(p)) {
        return Err(io::Error::other("invalid Workspace portal service set"));
    }
    Ok(pids)
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::isolation::finalize_privileges;
    use std::{
        env,
        ffi::CString,
        fs,
        io::Write,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::process::CommandExt,
        },
        path::{Path, PathBuf},
        process::{Child, Stdio},
        thread,
        time::{Duration, Instant},
    };

    pub struct PortalSession {
        children: Vec<Child>,
        address: String,
        runtime: PathBuf,
        home: PathBuf,
        display: std::ffi::OsString,
        plan: IsolationPlan,
        system_bus_address: Option<String>,
    }

    impl Drop for PortalSession {
        fn drop(&mut self) {
            for child in self.children.iter_mut().rev() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    impl PortalSession {
        /// Only private PID/home/runtime domains receive this service tree.
        /// Host Access keeps normal host session services and OS authorization.
        pub fn prepare(
            plan: IsolationPlan,
            system_bus_address: Option<&str>,
        ) -> io::Result<Option<Self>> {
            if !plan.pid_namespace || !plan.private_writable_paths {
                return Ok(None);
            }
            let Some(display) = env::var_os("OUTPOST_WAYLAND_DISPLAY") else {
                return Ok(None); // Non-graphical isolation tools have no portal UI.
            };
            if !plan.private_devices || unsafe { libc::geteuid() } != 0 {
                return Err(io::Error::other(
                    "portal setup requires private privileged startup",
                ));
            }
            let runtime = PathBuf::from(
                env::var_os("XDG_RUNTIME_DIR")
                    .ok_or_else(|| io::Error::other("portal runtime directory is absent"))?,
            );
            let home = PathBuf::from(
                env::var_os("HOME")
                    .ok_or_else(|| io::Error::other("portal home directory is absent"))?,
            );
            if !runtime.is_absolute() || !home.is_absolute() {
                return Err(io::Error::other("portal directories must be absolute"));
            }
            let address = format!("unix:path={}/bus", runtime.display());
            let mut session = Self {
                children: Vec::new(),
                address,
                runtime,
                home,
                display,
                plan,
                system_bus_address: system_bus_address.map(str::to_owned),
            };
            // No activation directories: services cannot escape the supervised tree
            // or reactivate Documents when the capability is disabled.
            let config = format!(
                "<busconfig><type>session</type><listen>{}</listen><auth>EXTERNAL</auth><policy context=\"default\"><allow user=\"{}\"/><allow own=\"*\"/><allow send_destination=\"*\"/><allow receive_sender=\"*\"/></policy></busconfig>",
                xml(&session.address),
                unsafe { libc::getuid() }
            );
            // A sealed anonymous file survives the read-only root and cannot be
            // replaced by an application before a bus configuration reload.
            let config = sealed_config(config.as_bytes())?;
            let config_fd = config.as_raw_fd();
            let mut command = session.command("/usr/bin/dbus-daemon", false)?;
            command
                .arg("--nofork")
                .arg(format!("--config-file=/proc/self/fd/{config_fd}"));
            unsafe {
                command.pre_exec(move || {
                    if libc::fcntl(config_fd, libc::F_SETFD, 0) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            let bus = command
                .spawn()
                .map_err(|e| io::Error::other(format!("start private bus: {e}")))?;
            session.children.push(bus);
            let bus_path = session.runtime.join("bus");
            session.wait_for(|| bus_path.exists())?;

            if plan.fuse_access {
                let device = FuseDevice::prepare(plan.host_filesystem_read_only)
                    .map_err(|e| io::Error::other(format!("prepare portal FUSE device: {e}")))?;
                for program in [
                    "/usr/libexec/xdg-permission-store",
                    "/usr/libexec/xdg-document-portal",
                ] {
                    let child = session
                        .command(program, program.ends_with("xdg-document-portal"))?
                        .spawn()
                        .map_err(|e| io::Error::other(format!("start {program}: {e}")))?;
                    session.children.push(child);
                }
                let doc_path = session.runtime.join("doc");
                session.wait_for(|| is_fuse_mount(&doc_path))?;
                device
                    .close()
                    .map_err(|e| io::Error::other(format!("seal portal FUSE device: {e}")))?;
            }
            // Start accessibility before GTK initializes its bus connection.
            let accessibility = session
                .command("/usr/libexec/at-spi-bus-launcher", false)?
                .arg("--launch-immediately")
                .spawn()?;
            session.children.push(accessibility);
            session.wait_for_bus_name("org.a11y.Bus")?;
            // These are ordinary restricted user processes. Only the document
            // mount setup above is exempt from the app's no-new-privileges flag.
            for program in [
                "/usr/libexec/xdg-desktop-portal-gtk",
                "/usr/libexec/xdg-desktop-portal",
            ] {
                let child = session.command(program, false)?.spawn()?;
                session.children.push(child);
            }
            session.wait_for_bus_name("org.freedesktop.portal.Desktop")?;
            session.check_children()?;
            Ok(Some(session))
        }

        fn wait_for_bus_name(&mut self, name: &str) -> io::Result<()> {
            let mut ready = self
                .command("/usr/bin/gdbus", false)?
                .args(["wait", "--session", "--timeout=5", name])
                .spawn()?;
            let deadline = Instant::now() + Duration::from_secs(6);
            loop {
                if let Some(status) = ready.try_wait()? {
                    if !status.success() {
                        return Err(io::Error::other(format!(
                            "Workspace service {name} did not become ready"
                        )));
                    }
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    let _ = ready.kill();
                    let _ = ready.wait();
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("Workspace service {name} readiness timed out"),
                    ));
                }
                thread::sleep(Duration::from_millis(20));
            }
        }

        pub fn configure(&self, command: &mut Command) {
            command
                .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
                .env("XDG_CURRENT_DESKTOP", "Outpost")
                .env(
                    SERVICE_PIDS_ENV,
                    self.children
                        .iter()
                        .map(|p| p.id().to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                );
        }

        fn command(&self, program: &str, trusted: bool) -> io::Result<Command> {
            let mut command = Command::new(program);
            command
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("HOME", &self.home)
                .env("XDG_RUNTIME_DIR", &self.runtime)
                .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
                .env("XDG_CURRENT_DESKTOP", "Outpost")
                .env("WAYLAND_DISPLAY", &self.display)
                .env("GDK_BACKEND", "wayland")
                .env("GSK_RENDERER", "cairo")
                .env("GTK_USE_PORTAL", "0")
                .env("GSETTINGS_BACKEND", "keyfile")
                .stdin(Stdio::null())
                .stdout(Stdio::null());
            if Path::new(PRIVATE_FLATPAK_DIR).is_dir() {
                command.env("FLATPAK_USER_DIR", PRIVATE_FLATPAK_DIR);
            }
            if let Some(address) = &self.system_bus_address {
                command.env("DBUS_SYSTEM_BUS_ADDRESS", address);
            }
            let plan = self.plan;
            // Single-threaded launcher. Never leak control/readiness/network FDs
            // into services; CLOEXEC preserves Rust's pre-exec error pipe.
            unsafe {
                command.pre_exec(move || {
                    if libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 4u32) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                    if trusted {
                        let uid = libc::getuid();
                        let gid = libc::getgid();
                        if libc::setgroups(0, std::ptr::null()) != 0
                            || libc::setresgid(gid, gid, gid) != 0
                            || libc::setresuid(uid, uid, uid) != 0
                        {
                            return Err(io::Error::last_os_error());
                        }
                    } else {
                        finalize_privileges(plan)?;
                    }
                    if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            Ok(command)
        }

        fn check_children(&mut self) -> io::Result<()> {
            for child in &mut self.children {
                if let Some(status) = child.try_wait()? {
                    return Err(io::Error::other(format!(
                        "Workspace portal service exited during startup: {status}"
                    )));
                }
            }
            Ok(())
        }

        fn wait_for(&mut self, ready: impl Fn() -> bool) -> io::Result<()> {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                self.check_children()?;
                if ready() {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "Workspace portal startup timed out",
                    ));
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    }

    fn sealed_config(contents: &[u8]) -> io::Result<fs::File> {
        let fd = unsafe {
            libc::memfd_create(
                c"outpost-portal-bus".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut file = unsafe { fs::File::from_raw_fd(fd) };
        file.write_all(contents)?;
        let seals =
            libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;
        if unsafe { libc::fcntl(fd, libc::F_ADD_SEALS, seals) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(file)
    }

    fn xml(value: &str) -> String {
        value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    fn is_fuse_mount(path: &Path) -> bool {
        use std::os::unix::ffi::OsStrExt;
        let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        let mut stat: libc::statfs = unsafe { std::mem::zeroed() };
        unsafe { libc::statfs(path.as_ptr(), &mut stat) == 0 && stat.f_type == 0x65735546 }
    }

    struct FuseDevice {
        read_only: bool,
    }
    impl FuseDevice {
        fn prepare(read_only: bool) -> io::Result<Self> {
            let guard = Self { read_only };
            if read_only {
                remount_devices(false)
                    .map_err(|e| io::Error::other(format!("make private devices writable: {e}")))?;
            }
            if unsafe {
                libc::mknod(
                    c"/dev/fuse".as_ptr(),
                    libc::S_IFCHR | 0o600,
                    libc::makedev(10, 229),
                )
            } != 0
            {
                return Err(io::Error::last_os_error());
            }
            if unsafe { libc::chown(c"/dev/fuse".as_ptr(), libc::getuid(), libc::getgid()) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(guard)
        }
        fn close(self) -> io::Result<()> {
            fs::remove_file("/dev/fuse")?;
            if self.read_only {
                remount_devices(true)?;
            }
            Ok(())
        }
    }
    impl Drop for FuseDevice {
        fn drop(&mut self) {
            let _ = fs::remove_file("/dev/fuse");
            if self.read_only {
                let _ = remount_devices(true);
            }
        }
    }
    fn remount_devices(read_only: bool) -> io::Result<()> {
        let flags = libc::MS_REMOUNT
            | libc::MS_NOSUID
            | libc::MS_NOEXEC
            | if read_only {
                libc::MS_BIND | libc::MS_RDONLY
            } else {
                0
            };
        if unsafe {
            libc::mount(
                std::ptr::null(),
                c"/dev".as_ptr(),
                std::ptr::null(),
                flags,
                std::ptr::null(),
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn bus_configuration_cannot_be_rewritten_or_truncated() {
            let mut config = sealed_config(b"<busconfig/>").unwrap();
            assert!(config.write_all(b"changed").is_err());
            assert!(config.set_len(0).is_err());
            assert_eq!(
                fs::read(format!("/proc/self/fd/{}", config.as_raw_fd())).unwrap(),
                b"<busconfig/>"
            );
        }
    }
}
#[cfg(target_os = "linux")]
pub use linux::PortalSession;

#[cfg(not(target_os = "linux"))]
pub struct PortalSession;
#[cfg(not(target_os = "linux"))]
impl PortalSession {
    pub fn prepare(
        _plan: IsolationPlan,
        _system_bus_address: Option<&str>,
    ) -> io::Result<Option<Self>> {
        Ok(None)
    }
    pub fn configure(&self, _command: &mut Command) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn service_identity_handoff_is_bounded_and_unambiguous() {
        assert_eq!(parse_service_pids("2,3,4").unwrap(), vec![2, 3, 4]);
        assert!(parse_service_pids("").unwrap().is_empty());
        for invalid in [
            "0",
            "1",
            "-1",
            "2,2",
            "2,",
            "2,3,4,5,6,7,8",
            "2147483648",
            "garbage",
        ] {
            assert!(parse_service_pids(invalid).is_err(), "{invalid}");
        }
    }
}
