use std::io;

use outpost_platform::{
    FolderShare, NetworkAccess, RootAccess, SealedWorkspacePolicy, WorkspaceCapability,
    WorkspaceProfile,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IsolationPlan {
    pub profile: WorkspaceProfile,
    pub root_access: RootAccess,
    pub network_access: NetworkAccess,
    pub user_namespace: bool,
    pub mount_namespace: bool,
    pub pid_namespace: bool,
    pub ipc_namespace: bool,
    pub uts_namespace: bool,
    pub network_namespace: bool,
    pub network_broker: bool,
    pub host_filesystem_read_only: bool,
    pub full_root_overlay: bool,
    pub private_writable_paths: bool,
    pub private_devices: bool,
    pub no_new_privileges: bool,
    pub persistent_storage: bool,
    pub camera_access: bool,
    pub microphone_access: bool,
    pub usb_access: bool,
    pub fuse_access: bool,
    pub system_bus_proxy: bool,
    pub account_management: bool,
    pub system_configuration: bool,
    pub software_management: bool,
}

impl IsolationPlan {
    pub fn from_policy(policy: &SealedWorkspacePolicy) -> io::Result<Self> {
        let profile = policy.profile();
        let root_access = policy.root_access();
        let network_access = policy.network_access();
        let disposable = profile.is_disposable();
        let network_broker =
            profile == WorkspaceProfile::Sandboxed && network_access == NetworkAccess::Enabled;
        let network_namespace = network_access == NetworkAccess::Disabled || network_broker;
        let camera_access = policy.capability_allowed(WorkspaceCapability::Camera);
        let microphone_access = policy.capability_allowed(WorkspaceCapability::Microphone);
        let usb_access = policy.capability_allowed(WorkspaceCapability::Usb);
        let fuse_access = policy.capability_allowed(WorkspaceCapability::Fuse);
        let persistent_storage = policy.capability_allowed(WorkspaceCapability::PersistentStorage);
        let restricted_devices =
            !camera_access || !microphone_access || !usb_access || !fuse_access;
        let system_bus_proxy = [
            WorkspaceCapability::AccountManagement,
            WorkspaceCapability::NetworkConfiguration,
            WorkspaceCapability::PowerActions,
            WorkspaceCapability::ServiceControl,
            WorkspaceCapability::SoftwareInstall,
            WorkspaceCapability::SoftwareUpdate,
            WorkspaceCapability::SystemConfiguration,
        ]
        .into_iter()
        .any(|capability| !policy.capability_allowed(capability));
        let account_management = policy.capability_allowed(WorkspaceCapability::AccountManagement);
        let system_configuration =
            policy.capability_allowed(WorkspaceCapability::SystemConfiguration);
        let software_management = policy.capability_allowed(WorkspaceCapability::SoftwareInstall)
            && policy.capability_allowed(WorkspaceCapability::SoftwareUpdate);
        let restricted_system_files =
            !account_management || !system_configuration || !software_management;
        let private_writable_paths = disposable || !persistent_storage;
        let full_root_overlay = profile == WorkspaceProfile::Ephemeral
            || (profile == WorkspaceProfile::HostAccess && !persistent_storage);

        Ok(Self {
            profile,
            root_access,
            network_access,
            user_namespace: false,
            mount_namespace: disposable
                || restricted_devices
                || !persistent_storage
                || system_bus_proxy
                || restricted_system_files,
            pid_namespace: disposable,
            ipc_namespace: disposable,
            uts_namespace: disposable,
            network_namespace,
            network_broker,
            host_filesystem_read_only: profile == WorkspaceProfile::Sandboxed,
            full_root_overlay,
            private_writable_paths,
            private_devices: disposable || restricted_devices,
            no_new_privileges: root_access == RootAccess::Blocked,
            persistent_storage,
            camera_access,
            microphone_access,
            usb_access,
            fuse_access,
            system_bus_proxy,
            account_management,
            system_configuration,
            software_management,
        })
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        env,
        ffi::{CString, OsStr},
        fs, io, mem,
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd},
            unix::{ffi::OsStrExt, fs::MetadataExt, process::CommandExt},
        },
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use outpost_platform::{SealedWorkspacePolicy, ShareAccess, WorkspaceCapability};

    use super::{FolderShare, IsolationPlan};

    const AT_RECURSIVE: libc::c_int = 0x8000;
    const CAP_SETPCAP: libc::c_ulong = 8;
    const MOUNT_ATTR_RDONLY: u64 = 0x0000_0001;
    const MOUNT_ATTR_NOSUID: u64 = 0x0000_0002;
    const MOUNT_ATTR_NODEV: u64 = 0x0000_0004;
    const MOUNT_ATTR_NOEXEC: u64 = 0x0000_0008;
    const SHARE_STAGING_ROOT: &str = "/.outpost-share-staging";
    const CAP_NET_ADMIN: libc::c_ulong = 12;
    const CAP_NET_RAW: libc::c_ulong = 13;
    const CAP_SYS_MODULE: libc::c_ulong = 16;
    const CAP_SYS_RAWIO: libc::c_ulong = 17;
    const CAP_SYS_PTRACE: libc::c_ulong = 19;
    const CAP_SYS_ADMIN: libc::c_ulong = 21;
    const CAP_SYS_BOOT: libc::c_ulong = 22;
    const CAP_SYS_TIME: libc::c_ulong = 25;
    const CAP_MKNOD: libc::c_ulong = 27;
    const SYSTEM_BUS_UPSTREAM: &str = "/run/outpost/system-bus-upstream";
    const SYSTEM_BUS_PROXY_ADDRESS: &str = "unix:path=/run/outpost/system-bus";

    pub struct SystemBusProxy {
        child: Child,
    }

    impl SystemBusProxy {
        pub fn pid(&self) -> u32 {
            self.child.id()
        }

        pub fn address(&self) -> &'static str {
            SYSTEM_BUS_PROXY_ADDRESS
        }
    }

    #[derive(Debug)]
    struct PreparedFolderShare {
        id: u64,
        access: ShareAccess,
        workspace_path: PathBuf,
        source: OwnedFd,
        mount: OwnedFd,
    }

    fn prepare_folder_shares(shares: &[FolderShare]) -> io::Result<Vec<PreparedFolderShare>> {
        shares
            .iter()
            .map(|share| {
                let source = open_share_directory(share.host_path()).map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!(
                            "could not prepare folder share {} from {}: {error}",
                            share.id(),
                            share.host_path().display()
                        ),
                    )
                })?;
                let mount = clone_share_mount(&source).map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!("could not pin folder share {}: {error}", share.id()),
                    )
                })?;
                Ok(PreparedFolderShare {
                    id: share.id(),
                    access: share.access(),
                    workspace_path: share.workspace_path().to_owned(),
                    source,
                    mount,
                })
            })
            .collect()
    }

    pub fn apply(plan: IsolationPlan, workspace: u32, shares: &[FolderShare]) -> io::Result<()> {
        set_parent_death_signal().map_err(|error| stage_error("parent death signal", error))?;
        require_privileged_setup(plan)?;
        let mut flags = 0;
        if plan.mount_namespace {
            flags |= libc::CLONE_NEWNS;
        }
        if plan.pid_namespace {
            flags |= libc::CLONE_NEWPID;
        }
        if plan.ipc_namespace {
            flags |= libc::CLONE_NEWIPC;
        }
        if plan.uts_namespace {
            flags |= libc::CLONE_NEWUTS;
        }
        if plan.network_namespace {
            flags |= libc::CLONE_NEWNET;
        }
        if flags != 0 {
            // SAFETY: flags are a fixed combination of Linux namespace constants.
            if unsafe { libc::unshare(flags) } < 0 {
                return Err(stage_error(
                    "workspace namespaces",
                    io::Error::last_os_error(),
                ));
            }
        }

        let shares = prepare_folder_shares(shares)
            .map_err(|error| stage_error("folder share preparation", error))?;

        if plan.uts_namespace {
            set_hostname(workspace).map_err(|error| stage_error("workspace hostname", error))?;
        }
        if plan.mount_namespace {
            make_mounts_private()
                .map_err(|error| stage_error("private mount propagation", error))?;
            if plan.private_devices && !plan.private_writable_paths {
                mount_private_devices(Path::new("/"), plan)
                    .map_err(|error| stage_error("private devices", error))?;
            }
            if plan.private_writable_paths || plan.system_bus_proxy {
                mount_private_outpost_runtime(plan)
                    .map_err(|error| stage_error("private Outpost runtime", error))?;
            }
            if plan.private_writable_paths {
                if plan.full_root_overlay {
                    mount_overlay_root(plan)
                        .map_err(|error| stage_error("disposable root overlay", error))?;
                } else {
                    mount_private_root(plan, &shares)
                        .map_err(|error| stage_error("private root", error))?;
                }
                prepare_share_destinations(&shares)
                    .map_err(|error| stage_error("share destinations", error))?;
            }
            if plan.host_filesystem_read_only {
                restrict_host_filesystem()
                    .map_err(|error| stage_error("read-only host filesystem", error))?;
            }
            if plan.private_writable_paths {
                mount_private_writable_paths()
                    .map_err(|error| stage_error("private writable paths", error))?;
                link_private_wayland_socket()
                    .map_err(|error| stage_error("private Wayland socket", error))?;
                link_private_media_sockets(plan)
                    .map_err(|error| stage_error("private media sockets", error))?;
            }
            if plan.full_root_overlay {
                mount_detached_folder_shares(&shares)
            } else {
                mount_folder_shares(&shares)
            }
            .map_err(|error| io::Error::new(error.kind(), format!("share mount: {error}")))?;
            restrict_workspace_devices(plan)
                .map_err(|error| stage_error("Workspace device policy", error))?;
            restrict_workspace_system_paths(plan)
                .map_err(|error| stage_error("Workspace system path policy", error))?;
        }
        if plan.network_namespace {
            bring_loopback_up().map_err(|error| stage_error("private loopback", error))?;
        }
        Ok(())
    }

    fn stage_error(stage: &str, error: io::Error) -> io::Error {
        io::Error::new(error.kind(), format!("{stage}: {error}"))
    }

    pub fn finalize_privileges(plan: IsolationPlan) -> io::Result<()> {
        if plan.no_new_privileges {
            drop_capability_bounding_set()
                .map_err(|error| stage_error("capability bounding set", error))?;
            drop_to_invoking_user().map_err(|error| stage_error("user credentials", error))?;
            clear_capability_sets().map_err(|error| stage_error("capability sets", error))?;
            set_no_new_privileges().map_err(|error| stage_error("no new privileges", error))?;
        } else {
            restrict_workspace_root_capabilities()
                .map_err(|error| stage_error("root capability boundary", error))?;
            drop_to_invoking_user().map_err(|error| stage_error("user credentials", error))?;
        }
        Ok(())
    }

    pub fn prepare_system_bus_proxy(
        plan: IsolationPlan,
        policy: &SealedWorkspacePolicy,
    ) -> io::Result<Option<SystemBusProxy>> {
        if !plan.system_bus_proxy {
            return Ok(None);
        }
        let source = Path::new(SYSTEM_BUS_UPSTREAM);
        if !source.exists() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the host system bus is unavailable",
            ));
        }
        let socket = Path::new("/run/outpost/system-bus");
        let uid = unsafe { libc::getuid() };
        let gid = unsafe { libc::getgid() };
        let mut command = Command::new("/usr/bin/xdg-dbus-proxy");
        command
            .arg(format!("unix:path={SYSTEM_BUS_UPSTREAM}"))
            .arg(socket)
            .arg("--filter")
            .args(system_bus_proxy_arguments(policy))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());
        // SAFETY: this runs after fork and before exec in the single-threaded
        // privileged launcher. It uses only async-signal-safe syscalls, gives
        // the proxy a mount view that retains the original bus socket, then
        // irreversibly drops every user/group credential before proxy code runs.
        unsafe {
            command.pre_exec(move || {
                if libc::unshare(libc::CLONE_NEWNS) < 0 {
                    return Err(io::Error::last_os_error());
                }
                // The inherited root is commonly a shared mount. Make this
                // private before the parent masks the original bus socket so
                // the proxy retains its own reachable upstream boundary.
                if libc::mount(
                    std::ptr::null(),
                    c"/".as_ptr(),
                    std::ptr::null(),
                    libc::MS_REC | libc::MS_PRIVATE,
                    std::ptr::null(),
                ) < 0
                {
                    return Err(io::Error::last_os_error());
                }
                // A Sandboxed Workspace has a read-only runtime directory. Only
                // the proxy's own view becomes writable, to bind its socket.
                if libc::mount(
                    std::ptr::null(),
                    c"/run/outpost".as_ptr(),
                    std::ptr::null(),
                    libc::MS_REMOUNT | libc::MS_BIND | libc::MS_NOSUID | libc::MS_NODEV,
                    std::ptr::null(),
                ) < 0
                {
                    return Err(io::Error::last_os_error());
                }
                if libc::setgroups(0, std::ptr::null()) < 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::setgid(gid) < 0 || libc::setuid(uid) < 0 {
                    return Err(io::Error::last_os_error());
                }
                // Credential changes clear PDEATHSIG, so bind the proxy lifetime
                // only after the final irreversible UID/GID transition.
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn()?;

        let deadline = Instant::now() + Duration::from_secs(2);
        while !socket.exists() {
            if let Some(status) = child.try_wait()? {
                return Err(io::Error::other(format!(
                    "the Workspace system-bus proxy exited before readiness: {status}"
                )));
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the Workspace system-bus proxy did not become ready",
                ));
            }
            thread::sleep(Duration::from_millis(10));
        }
        // The proxy already owns a private mount view. Hide both routes in the
        // application's view before starting any Workspace processes.
        if let Err(error) = mask_runtime_endpoint(source)
            .and_then(|()| mask_runtime_endpoint(Path::new("/run/dbus/system_bus_socket")))
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(Some(SystemBusProxy { child }))
    }

    fn system_bus_proxy_arguments(policy: &SealedWorkspacePolicy) -> Vec<String> {
        let mut services = Vec::new();
        let mut allow = |capability, names: &[&str]| {
            if policy.capability_allowed(capability) {
                services.extend(names.iter().map(|name| format!("--talk={name}")));
            }
        };
        allow(
            WorkspaceCapability::AccountManagement,
            &["org.freedesktop.Accounts"],
        );
        allow(
            WorkspaceCapability::NetworkConfiguration,
            &["org.freedesktop.NetworkManager"],
        );
        allow(
            WorkspaceCapability::PowerActions,
            &["org.freedesktop.login1"],
        );
        allow(
            WorkspaceCapability::ServiceControl,
            &["org.freedesktop.systemd1"],
        );
        allow(
            WorkspaceCapability::SystemConfiguration,
            &[
                "org.freedesktop.hostname1",
                "org.freedesktop.locale1",
                "org.freedesktop.timedate1",
            ],
        );
        drop(allow);
        if policy.capability_allowed(WorkspaceCapability::SoftwareInstall)
            && policy.capability_allowed(WorkspaceCapability::SoftwareUpdate)
        {
            services.push("--talk=org.freedesktop.PackageKit".to_owned());
        }
        services
    }

    pub fn fork_pid_namespace_child(enabled: bool) -> io::Result<Option<i32>> {
        if !enabled {
            return Ok(None);
        }
        // CLONE_NEWPID was applied before this fork. The child becomes PID 1 in
        // the new namespace while this launcher remains the compositor-owned monitor.
        // SAFETY: no Rust locks or additional threads exist in the launcher.
        let pid = unsafe { libc::fork() };
        if pid < 0 {
            return Err(io::Error::last_os_error());
        }
        if pid == 0 {
            set_parent_death_signal()?;
            mount_proc()?;
            Ok(None)
        } else {
            Ok(Some(pid))
        }
    }

    pub fn wait_for_namespace_child(pid: i32) -> io::Result<i32> {
        let mut status = 0;
        loop {
            // SAFETY: pid is the direct child returned by fork and status is writable.
            let waited = unsafe { libc::waitpid(pid, &mut status, 0) };
            if waited == pid {
                return Ok(status);
            }
            if waited < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
        }
    }

    fn set_parent_death_signal() -> io::Result<()> {
        // SAFETY: prctl receives the documented integer-only PR_SET_PDEATHSIG contract.
        if unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn require_privileged_setup(plan: IsolationPlan) -> io::Result<()> {
        if (plan.mount_namespace || plan.network_namespace) && unsafe { libc::geteuid() } != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "isolated Workspace setup requires the privileged Outpost launcher",
            ));
        }
        Ok(())
    }

    fn make_mounts_private() -> io::Result<()> {
        mount(
            None,
            Path::new("/"),
            None,
            libc::MS_REC | libc::MS_PRIVATE,
            None,
        )
    }

    fn restrict_host_filesystem() -> io::Result<()> {
        apply_mount_attributes(Path::new("/"), MOUNT_ATTR_RDONLY, 0)
    }

    fn mount_private_root(plan: IsolationPlan, shares: &[PreparedFolderShare]) -> io::Result<()> {
        let uid = unsafe { libc::getuid() };
        let gid = unsafe { libc::getgid() };
        let options = format!("mode=1777,uid={uid},gid={gid}");
        mount(
            Some(OsStr::new("tmpfs")),
            Path::new("/tmp"),
            Some(OsStr::new("tmpfs")),
            libc::MS_NOSUID | libc::MS_NODEV,
            Some(OsStr::new(&options)),
        )?;

        let new_root = Path::new("/tmp/.outpost-root");
        fs::create_dir(new_root)?;
        mount(
            Some(OsStr::new("tmpfs")),
            new_root,
            Some(OsStr::new("tmpfs")),
            libc::MS_NOSUID | libc::MS_NODEV,
            Some(OsStr::new("mode=0755")),
        )?;
        label_private_root(new_root)?;

        for entry in fs::read_dir("/")? {
            let entry = entry?;
            let name = entry.file_name();
            if name == OsStr::new("tmp") || name == OsStr::new("dev") {
                continue;
            }
            let source = entry.path();
            let target = new_root.join(&name);
            let metadata = fs::symlink_metadata(&source)?;
            if metadata.file_type().is_symlink() {
                std::os::unix::fs::symlink(fs::read_link(&source)?, &target)?;
            } else if metadata.is_dir() {
                fs::create_dir(&target)?;
                mount(
                    Some(source.as_os_str()),
                    &target,
                    None,
                    libc::MS_BIND | libc::MS_REC,
                    None,
                )?;
            } else if metadata.is_file() {
                fs::File::create(&target)?;
                mount(Some(source.as_os_str()), &target, None, libc::MS_BIND, None)?;
            }
        }
        fs::create_dir(new_root.join("tmp"))?;
        mount_private_devices(new_root, plan)?;
        stage_folder_shares(new_root, shares)?;
        pivot_to_root(new_root)
    }

    fn mount_overlay_root(plan: IsolationPlan) -> io::Result<()> {
        // OverlayFS does not reproduce nested mounts from its lower tree. Keep
        // the staged display/media sockets as mounts, rather than lower files.
        let runtime = clone_mount(Path::new("/run/outpost"), true)?;
        let lower = clone_root_mount()?;
        mount(
            Some(OsStr::new("tmpfs")),
            Path::new("/tmp"),
            Some(OsStr::new("tmpfs")),
            libc::MS_NOSUID | libc::MS_NODEV,
            Some(OsStr::new("mode=1777")),
        )?;
        let state = Path::new("/tmp/.outpost-overlay");
        let lower_path = state.join("lower");
        let upper = state.join("upper");
        let work = state.join("work");
        let merged = state.join("root");
        fs::create_dir(state)?;
        mount(
            Some(OsStr::new("tmpfs")),
            state,
            Some(OsStr::new("tmpfs")),
            libc::MS_NOSUID | libc::MS_NODEV,
            Some(OsStr::new("mode=0700")),
        )?;
        for directory in [&lower_path, &upper, &work, &merged] {
            fs::create_dir(directory)?;
        }
        move_detached_mount(&lower, &lower_path)?;
        let options = format!(
            "lowerdir={},upperdir={},workdir={}",
            lower_path.display(),
            upper.display(),
            work.display()
        );
        mount(
            Some(OsStr::new("overlay")),
            &merged,
            Some(OsStr::new("overlay")),
            0,
            Some(OsStr::new(&options)),
        )?;
        label_private_root(&merged)?;
        let runtime_path = merged.join("run/outpost");
        fs::create_dir_all(&runtime_path)?;
        move_detached_mount(&runtime, &runtime_path)?;
        apply_mount_attributes(&lower_path, MOUNT_ATTR_RDONLY, 0)?;
        mount_private_devices(&merged, plan)?;
        pivot_to_root(&merged)
    }

    fn mount_private_devices(root: &Path, plan: IsolationPlan) -> io::Result<()> {
        let devices = root.join("dev");
        let staged_devices = if devices == Path::new("/dev") {
            let staging = PathBuf::from(format!("/run/outpost/.device-source-{}", unsafe {
                libc::getpid()
            }));
            fs::create_dir(&staging)?;
            mount(
                Some(OsStr::new("/dev")),
                &staging,
                None,
                libc::MS_BIND | libc::MS_REC,
                None,
            )?;
            Some(staging)
        } else {
            None
        };
        let host_devices = staged_devices.as_deref().unwrap_or(Path::new("/dev"));
        if !devices.is_dir() {
            fs::create_dir(&devices)?;
        }
        mount(
            Some(OsStr::new("tmpfs")),
            &devices,
            Some(OsStr::new("tmpfs")),
            libc::MS_NOSUID | libc::MS_NOEXEC,
            Some(OsStr::new("mode=0755")),
        )?;

        for name in ["null", "zero", "full", "random", "urandom", "tty"] {
            let source = host_devices.join(name);
            let target = devices.join(name);
            fs::File::create(&target)?;
            mount(Some(source.as_os_str()), &target, None, libc::MS_BIND, None)?;
        }

        let points = devices.join("pts");
        fs::create_dir(&points)?;
        mount(
            Some(OsStr::new("devpts")),
            &points,
            Some(OsStr::new("devpts")),
            libc::MS_NOSUID | libc::MS_NOEXEC,
            Some(OsStr::new("newinstance,ptmxmode=0666,mode=0620,gid=5")),
        )?;
        fs::create_dir(devices.join("shm"))?;
        std::os::unix::fs::symlink("pts/ptmx", devices.join("ptmx"))?;
        std::os::unix::fs::symlink("/proc/self/fd", devices.join("fd"))?;
        std::os::unix::fs::symlink("/proc/self/fd/0", devices.join("stdin"))?;
        std::os::unix::fs::symlink("/proc/self/fd/1", devices.join("stdout"))?;
        std::os::unix::fs::symlink("/proc/self/fd/2", devices.join("stderr"))?;

        let host_dri = host_devices.join("dri");
        if host_dri.is_dir() {
            let private_dri = devices.join("dri");
            fs::create_dir(&private_dri)?;
            for entry in fs::read_dir(host_dri)? {
                let entry = entry?;
                let name = entry.file_name();
                if !name.as_bytes().starts_with(b"renderD") {
                    continue;
                }
                let target = private_dri.join(&name);
                fs::File::create(&target)?;
                mount(
                    Some(entry.path().as_os_str()),
                    &target,
                    None,
                    libc::MS_BIND,
                    None,
                )?;
            }
        }
        if plan.camera_access {
            for entry in fs::read_dir(host_devices)? {
                let entry = entry?;
                let name = entry.file_name();
                if name.as_bytes().starts_with(b"video") || name.as_bytes().starts_with(b"media") {
                    bind_device_node(&entry.path(), &devices.join(name))?;
                }
            }
        }
        let host_sound = host_devices.join("snd");
        if plan.microphone_access && host_sound.is_dir() {
            bind_device_directory(&host_sound, &devices.join("snd"))?;
        }
        let host_usb = host_devices.join("bus/usb");
        if plan.usb_access && host_usb.is_dir() {
            bind_device_directory(&host_usb, &devices.join("bus/usb"))?;
        }
        if let Some(staging) = staged_devices {
            let staging_path = os_cstring(staging.as_os_str())?;
            // SAFETY: staging is a private recursive bind mount owned by this namespace.
            if unsafe { libc::umount2(staging_path.as_ptr(), libc::MNT_DETACH) } < 0 {
                return Err(io::Error::last_os_error());
            }
            fs::remove_dir(staging)?;
        }
        Ok(())
    }

    fn bind_device_node(source: &Path, target: &Path) -> io::Result<()> {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::File::create(target)?;
        mount(Some(source.as_os_str()), target, None, libc::MS_BIND, None)
    }

    fn bind_device_directory(source: &Path, target: &Path) -> io::Result<()> {
        fs::create_dir_all(target)?;
        mount(
            Some(source.as_os_str()),
            target,
            None,
            libc::MS_BIND | libc::MS_REC,
            None,
        )
    }

    fn restrict_workspace_devices(plan: IsolationPlan) -> io::Result<()> {
        if !plan.microphone_access {
            let runtime = invoking_runtime_dir();
            mask_runtime_endpoint(&runtime.join("pipewire-0"))?;
            mask_runtime_endpoint(&runtime.join("pulse/native"))?;
        }
        Ok(())
    }

    fn restrict_workspace_system_paths(plan: IsolationPlan) -> io::Result<()> {
        if !plan.system_configuration {
            make_read_only_boundary(Path::new("/etc"))?;
        } else if !plan.account_management {
            for path in [
                "/etc/group",
                "/etc/gshadow",
                "/etc/passwd",
                "/etc/shadow",
                "/etc/subgid",
                "/etc/subuid",
            ] {
                make_read_only_boundary(Path::new(path))?;
            }
        }
        if !plan.software_management {
            for path in [
                "/boot",
                "/opt",
                "/usr",
                "/var/cache/dnf",
                "/var/lib/dnf",
                "/var/lib/rpm",
            ] {
                make_read_only_boundary(Path::new(path))?;
            }
            if plan.system_configuration {
                for path in ["/etc/dnf", "/etc/yum.repos.d"] {
                    make_read_only_boundary(Path::new(path))?;
                }
            }
        }
        Ok(())
    }

    fn make_read_only_boundary(path: &Path) -> io::Result<()> {
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let flags = if metadata.is_dir() {
            libc::MS_BIND | libc::MS_REC
        } else {
            libc::MS_BIND
        };
        mount(Some(path.as_os_str()), path, None, flags, None)?;
        apply_mount_attributes(path, MOUNT_ATTR_RDONLY, 0)
    }

    fn mask_runtime_endpoint(path: &Path) -> io::Result<()> {
        if !path.exists() {
            return Ok(());
        }
        mount(
            Some(OsStr::new("/dev/null")),
            path,
            None,
            libc::MS_BIND,
            None,
        )
    }

    fn label_private_root(root: &Path) -> io::Result<()> {
        if !Path::new("/sys/fs/selinux/enforce").is_file() {
            return Ok(());
        }
        let root = os_cstring(root.as_os_str())?;
        let name = CString::new("security.selinux").expect("fixed xattr name contains no NUL");
        let label = b"system_u:object_r:root_t:s0\0";
        // SAFETY: root, name, and label are initialized and remain live for the syscall.
        if unsafe {
            libc::setxattr(
                root.as_ptr(),
                name.as_ptr(),
                label.as_ptr().cast(),
                label.len(),
                0,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn clone_root_mount() -> io::Result<OwnedFd> {
        clone_mount(Path::new("/"), true)
    }

    fn clone_mount(path: &Path, recursive: bool) -> io::Result<OwnedFd> {
        let path = os_cstring(path.as_os_str())?;
        let mut flags = libc::OPEN_TREE_CLONE | libc::OPEN_TREE_CLOEXEC;
        if recursive {
            flags |= libc::AT_RECURSIVE as u32;
        }
        // SAFETY: path is a live absolute path and flags request a detached clone.
        let descriptor =
            unsafe { libc::syscall(libc::SYS_open_tree, libc::AT_FDCWD, path.as_ptr(), flags) };
        if descriptor < 0 {
            return Err(io::Error::last_os_error());
        }
        let descriptor = i32::try_from(descriptor)
            .map_err(|_| io::Error::other("root mount descriptor is outside the fd range"))?;
        // SAFETY: open_tree returned this newly owned descriptor.
        Ok(unsafe { OwnedFd::from_raw_fd(descriptor) })
    }

    fn stage_folder_shares(new_root: &Path, shares: &[PreparedFolderShare]) -> io::Result<()> {
        let root = new_root.join(SHARE_STAGING_ROOT.trim_start_matches('/'));
        match fs::create_dir(&root) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && root.is_dir() => {}
            Err(error) => return Err(error),
        }
        for share in shares {
            let target = root.join(share.id.to_string());
            match fs::create_dir(&target) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && target.is_dir() => {}
                Err(error) => return Err(error),
            }
            move_detached_mount(&share.mount, &target).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("could not stage share {}: {error}", share.id),
                )
            })?;
            verify_share_identity(share, &target)?;
        }
        Ok(())
    }

    fn clone_share_mount(source: &OwnedFd) -> io::Result<OwnedFd> {
        let empty = CString::new("").expect("empty path contains no NUL");
        let flags = libc::OPEN_TREE_CLONE | libc::OPEN_TREE_CLOEXEC | libc::AT_EMPTY_PATH as u32;
        // SAFETY: source is a pinned directory descriptor and empty requests that descriptor.
        let descriptor = unsafe {
            libc::syscall(
                libc::SYS_open_tree,
                source.as_raw_fd(),
                empty.as_ptr(),
                flags,
            )
        };
        if descriptor < 0 {
            return Err(io::Error::last_os_error());
        }
        let descriptor = i32::try_from(descriptor)
            .map_err(|_| io::Error::other("share mount descriptor is outside the fd range"))?;
        // SAFETY: open_tree returned this newly owned descriptor.
        Ok(unsafe { OwnedFd::from_raw_fd(descriptor) })
    }

    fn move_detached_mount(source: &OwnedFd, target: &Path) -> io::Result<()> {
        let empty = CString::new("").expect("empty path contains no NUL");
        let target = os_cstring(target.as_os_str())?;
        // SAFETY: source owns a detached mount and target is a live directory path.
        if unsafe {
            libc::syscall(
                libc::SYS_move_mount,
                source.as_raw_fd(),
                empty.as_ptr(),
                libc::AT_FDCWD,
                target.as_ptr(),
                libc::MOVE_MOUNT_F_EMPTY_PATH,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn pivot_to_root(new_root: &Path) -> io::Result<()> {
        let old_root = new_root.join(".old-root");
        fs::create_dir(&old_root)?;
        env::set_current_dir(new_root)?;
        let new_root = CString::new(".").expect("fixed path contains no NUL");
        let old_root = CString::new(".old-root").expect("fixed path contains no NUL");
        // SAFETY: both paths are directories on the same private mount and the
        // process is single-threaded while replacing its mount-namespace root.
        if unsafe { libc::syscall(libc::SYS_pivot_root, new_root.as_ptr(), old_root.as_ptr()) } < 0
        {
            return Err(io::Error::last_os_error());
        }
        env::set_current_dir("/")?;
        let old_root = CString::new("/.old-root").expect("fixed path contains no NUL");
        // SAFETY: old_root names the detached former root inside this namespace.
        if unsafe { libc::umount2(old_root.as_ptr(), libc::MNT_DETACH) } < 0 {
            return Err(io::Error::last_os_error());
        }
        fs::remove_dir("/.old-root")
    }

    fn prepare_share_destinations(shares: &[PreparedFolderShare]) -> io::Result<()> {
        for share in shares {
            fs::create_dir_all(&share.workspace_path)?;
        }
        Ok(())
    }

    fn mount_private_writable_paths() -> io::Result<()> {
        let uid = unsafe { libc::getuid() };
        let gid = unsafe { libc::getgid() };
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
        let runtime = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(format!("/run/user/{uid}")));
        for path in [
            home.as_path(),
            Path::new("/tmp"),
            Path::new("/var/tmp"),
            Path::new("/dev/shm"),
            runtime.as_path(),
        ] {
            if !path.is_dir() {
                fs::create_dir_all(path)?;
            }
            let mode = if path == home || path == runtime {
                "0700"
            } else {
                "1777"
            };
            let options = format!("mode={mode},uid={uid},gid={gid}");
            mount(
                Some(OsStr::new("tmpfs")),
                path,
                Some(OsStr::new("tmpfs")),
                libc::MS_NOSUID | libc::MS_NODEV,
                Some(OsStr::new(&options)),
            )?;
        }
        Ok(())
    }

    fn mount_private_outpost_runtime(plan: IsolationPlan) -> io::Result<()> {
        let uid = unsafe { libc::getuid() };
        let gid = unsafe { libc::getgid() };
        let path = Path::new("/run/outpost");
        if !path.is_dir() {
            fs::create_dir_all(path)?;
        }
        let options = format!("mode=0700,uid={uid},gid={gid}");
        mount(
            Some(OsStr::new("tmpfs")),
            path,
            Some(OsStr::new("tmpfs")),
            libc::MS_NOSUID | libc::MS_NODEV,
            Some(OsStr::new(&options)),
        )?;
        if plan.system_bus_proxy {
            // /run is a nested host mount and is not reproduced by OverlayFS.
            // Carry only this endpoint through the already-private runtime;
            // prepare_system_bus_proxy masks it after the proxy forks its view.
            stage_runtime_endpoint(
                Path::new("/run/dbus/system_bus_socket"),
                Path::new(SYSTEM_BUS_UPSTREAM),
            )?;
        }
        if plan.private_writable_paths {
            stage_flatpak_installation(path)?;
        }
        if let Some(display) = env::var_os("OUTPOST_WAYLAND_DISPLAY") {
            let runtime = invoking_runtime_dir();
            let source = runtime.join(&display);
            let target = path.join("wayland-display");
            fs::File::create(&target)?;
            mount(Some(source.as_os_str()), &target, None, libc::MS_BIND, None)?;
            if plan.microphone_access {
                stage_runtime_endpoint(&runtime.join("pipewire-0"), &path.join("pipewire-0"))?;
                stage_runtime_endpoint(&runtime.join("pulse/native"), &path.join("pulse-native"))?;
            }
        }
        Ok(())
    }

    fn stage_flatpak_installation(runtime: &Path) -> io::Result<()> {
        let source = env::var_os("FLATPAK_USER_DIR")
            .map(PathBuf::from)
            .or_else(|| env::var_os("XDG_DATA_HOME").map(|p| PathBuf::from(p).join("flatpak")))
            .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share/flatpak")))
            .ok_or_else(|| io::Error::other("Flatpak installation home is absent"))?;
        if !source.is_absolute() {
            return Err(io::Error::other(
                "Flatpak installation path must be absolute",
            ));
        }
        if !source.try_exists()? {
            return Ok(());
        }
        let target = runtime.join("flatpak");
        fs::create_dir(&target)?;
        mount(
            Some(source.as_os_str()),
            &target,
            None,
            libc::MS_BIND | libc::MS_REC,
            None,
        )?;
        // Share package availability, never writable host installation state.
        apply_mount_attributes(
            &target,
            MOUNT_ATTR_RDONLY | MOUNT_ATTR_NOSUID | MOUNT_ATTR_NODEV,
            0,
        )
    }

    fn link_private_wayland_socket() -> io::Result<()> {
        let runtime = invoking_runtime_dir();
        let Some(display) = env::var_os("OUTPOST_WAYLAND_DISPLAY") else {
            return Ok(());
        };
        std::os::unix::fs::symlink("/run/outpost/wayland-display", runtime.join(display))
    }

    fn stage_runtime_endpoint(source: &Path, target: &Path) -> io::Result<()> {
        if !source.exists() {
            return Ok(());
        }
        fs::File::create(target)?;
        mount(Some(source.as_os_str()), target, None, libc::MS_BIND, None)
    }

    fn link_private_media_sockets(plan: IsolationPlan) -> io::Result<()> {
        if !plan.microphone_access {
            return Ok(());
        }
        let runtime = invoking_runtime_dir();
        if Path::new("/run/outpost/pipewire-0").exists() {
            std::os::unix::fs::symlink("/run/outpost/pipewire-0", runtime.join("pipewire-0"))?;
        }
        if Path::new("/run/outpost/pulse-native").exists() {
            fs::create_dir_all(runtime.join("pulse"))?;
            std::os::unix::fs::symlink("/run/outpost/pulse-native", runtime.join("pulse/native"))?;
        }
        Ok(())
    }

    fn invoking_runtime_dir() -> PathBuf {
        let uid = unsafe { libc::getuid() };
        env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(format!("/run/user/{uid}")))
    }

    fn open_share_directory(path: &Path) -> io::Result<OwnedFd> {
        let path = os_cstring(path.as_os_str())?;
        // libc marks the kernel ABI structure non-exhaustive; zero initialization
        // is the forward-compatible contract for fields this version does not use.
        let mut how: libc::open_how = unsafe { mem::zeroed() };
        how.flags = (libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC) as u64;
        how.resolve = libc::RESOLVE_NO_MAGICLINKS | libc::RESOLVE_NO_SYMLINKS;
        // SAFETY: path and open_how are initialized and remain live for the syscall.
        let descriptor = unsafe {
            libc::syscall(
                libc::SYS_openat2,
                libc::AT_FDCWD,
                path.as_ptr(),
                &raw const how,
                mem::size_of::<libc::open_how>(),
            )
        };
        if descriptor < 0 {
            return Err(io::Error::last_os_error());
        }
        let descriptor = i32::try_from(descriptor)
            .map_err(|_| io::Error::other("share descriptor is outside the fd range"))?;
        // SAFETY: openat2 returned this newly owned descriptor.
        Ok(unsafe { OwnedFd::from_raw_fd(descriptor) })
    }

    fn mount_folder_shares(shares: &[PreparedFolderShare]) -> io::Result<()> {
        for share in shares {
            let target = &share.workspace_path;
            fs::create_dir_all(target)?;
            let source = Path::new(SHARE_STAGING_ROOT).join(share.id.to_string());
            mount(Some(source.as_os_str()), target, None, libc::MS_MOVE, None).map_err(
                |error| {
                    io::Error::new(
                        error.kind(),
                        format!("could not move share {}: {error}", share.id),
                    )
                },
            )?;
            verify_share_identity(share, target)?;
            apply_share_attributes(target, share.access).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("could not restrict share {}: {error}", share.id),
                )
            })?;
        }
        Ok(())
    }

    fn mount_detached_folder_shares(shares: &[PreparedFolderShare]) -> io::Result<()> {
        for share in shares {
            let target = &share.workspace_path;
            fs::create_dir_all(target).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!(
                        "could not create destination {} for share {}: {error}",
                        target.display(),
                        share.id
                    ),
                )
            })?;
            move_detached_mount(&share.mount, target).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("could not attach share {}: {error}", share.id),
                )
            })?;
            verify_attached_share_identity(share, target).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("could not verify share {}: {error}", share.id),
                )
            })?;
            apply_share_attributes(target, share.access).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("could not restrict share {}: {error}", share.id),
                )
            })?;
        }
        Ok(())
    }

    fn verify_share_identity(share: &PreparedFolderShare, target: &Path) -> io::Result<()> {
        let source = fs::metadata(format!("/proc/self/fd/{}", share.source.as_raw_fd()))?;
        let mounted = fs::metadata(target)?;
        if source.dev() == mounted.dev() && source.ino() == mounted.ino() {
            return Ok(());
        }
        let target_c = os_cstring(target.as_os_str())?;
        // SAFETY: target is a live C string naming the mount just created here.
        unsafe { libc::umount2(target_c.as_ptr(), libc::MNT_DETACH) };
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("folder share {} changed while it was mounted", share.id),
        ))
    }

    fn verify_attached_share_identity(
        share: &PreparedFolderShare,
        target: &Path,
    ) -> io::Result<()> {
        let mounted = fs::metadata(target)?;
        // The host pathname and procfs descriptor link are intentionally absent
        // after pivot_root, so compare the still-open pinned descriptor directly.
        let mut source: libc::stat = unsafe { mem::zeroed() };
        // SAFETY: source is initialized storage and the descriptor remains owned.
        if unsafe { libc::fstat(share.source.as_raw_fd(), &raw mut source) } < 0 {
            return Err(io::Error::last_os_error());
        }
        if source.st_dev == mounted.dev() && source.st_ino == mounted.ino() {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("folder share {} changed while it was mounted", share.id),
            ))
        }
    }

    fn share_mount_attributes(access: ShareAccess) -> (u64, u64) {
        let baseline = MOUNT_ATTR_NOSUID | MOUNT_ATTR_NODEV;
        match access {
            ShareAccess::ReadOnly => (baseline | MOUNT_ATTR_RDONLY | MOUNT_ATTR_NOEXEC, 0),
            ShareAccess::ReadWrite => (baseline, MOUNT_ATTR_RDONLY),
        }
    }

    #[repr(C)]
    struct MountAttributes {
        set: u64,
        clear: u64,
        propagation: u64,
        user_namespace: u64,
    }

    fn apply_share_attributes(target: &Path, access: ShareAccess) -> io::Result<()> {
        let (set, clear) = share_mount_attributes(access);
        apply_mount_attributes(target, set, clear)
    }

    fn apply_mount_attributes(target: &Path, set: u64, clear: u64) -> io::Result<()> {
        let target = os_cstring(target.as_os_str())?;
        let attributes = MountAttributes {
            set,
            clear,
            propagation: 0,
            user_namespace: 0,
        };
        // SAFETY: target and attributes are initialized and live for the syscall.
        if unsafe {
            libc::syscall(
                libc::SYS_mount_setattr,
                libc::AT_FDCWD,
                target.as_ptr(),
                AT_RECURSIVE,
                &raw const attributes,
                mem::size_of::<MountAttributes>(),
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn mount_proc() -> io::Result<()> {
        mount(
            Some(OsStr::new("proc")),
            Path::new("/proc"),
            Some(OsStr::new("proc")),
            libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC,
            None,
        )
    }

    fn mount(
        source: Option<&OsStr>,
        target: &Path,
        filesystem: Option<&OsStr>,
        flags: libc::c_ulong,
        data: Option<&OsStr>,
    ) -> io::Result<()> {
        let source = source.map(os_cstring).transpose()?;
        let target = os_cstring(target.as_os_str())?;
        let filesystem = filesystem.map(os_cstring).transpose()?;
        let data = data.map(os_cstring).transpose()?;
        // SAFETY: all optional pointers either reference live C strings or are null.
        if unsafe {
            libc::mount(
                source
                    .as_ref()
                    .map_or(std::ptr::null(), |value| value.as_ptr()),
                target.as_ptr(),
                filesystem
                    .as_ref()
                    .map_or(std::ptr::null(), |value| value.as_ptr()),
                flags,
                data.as_ref()
                    .map_or(std::ptr::null(), |value| value.as_ptr().cast()),
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn os_cstring(value: &OsStr) -> io::Result<CString> {
        CString::new(value.as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))
    }

    fn set_hostname(workspace: u32) -> io::Result<()> {
        let hostname = CString::new(format!("outpost-workspace-{workspace}"))
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid hostname"))?;
        // SAFETY: hostname points to initialized bytes and its length excludes the NUL.
        if unsafe { libc::sethostname(hostname.as_ptr(), hostname.as_bytes().len()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn bring_loopback_up() -> io::Result<()> {
        #[repr(C)]
        struct InterfaceRequest {
            name: [libc::c_char; libc::IFNAMSIZ],
            flags: libc::c_short,
            padding: [u8; 22],
        }
        let mut request = InterfaceRequest {
            name: [0; libc::IFNAMSIZ],
            flags: 0,
            padding: [0; 22],
        };
        for (target, source) in request.name.iter_mut().zip(b"lo\0") {
            *target = *source as libc::c_char;
        }
        // SAFETY: socket arguments are fixed and return a newly owned descriptor.
        let socket =
            unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
        if socket < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: ioctl receives a live socket and a correctly sized Linux ifreq layout.
        let get_result = unsafe { libc::ioctl(socket, 0x8913, &mut request) };
        if get_result == 0 {
            request.flags |= libc::IFF_UP as libc::c_short;
        }
        // SAFETY: same live socket and request layout as above.
        let set_result = if get_result == 0 {
            unsafe { libc::ioctl(socket, 0x8914, &request) }
        } else {
            -1
        };
        // SAFETY: socket is uniquely owned by this function.
        unsafe { libc::close(socket) };
        if get_result < 0 || set_result < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    #[repr(C)]
    struct CapabilityHeader {
        version: u32,
        pid: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CapabilityData {
        effective: u32,
        permitted: u32,
        inheritable: u32,
    }

    fn drop_capability_bounding_set() -> io::Result<()> {
        // Remove ambient and bounding capabilities before clearing effective sets.
        // SAFETY: PR_CAP_AMBIENT_CLEAR_ALL accepts only zero trailing arguments.
        if unsafe {
            libc::prctl(
                libc::PR_CAP_AMBIENT,
                libc::PR_CAP_AMBIENT_CLEAR_ALL,
                0,
                0,
                0,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        for capability in (0..=63).filter(|capability| *capability != CAP_SETPCAP) {
            drop_bounding_capability(capability)?;
        }
        // CAP_SETPCAP is the authority needed to close the bounding set. Drop
        // it only after every other supported capability has been removed.
        drop_bounding_capability(CAP_SETPCAP)
    }

    fn drop_bounding_capability(capability: libc::c_ulong) -> io::Result<()> {
        // SAFETY: capability is bounded and unused prctl arguments are zero.
        if unsafe { libc::prctl(libc::PR_CAPBSET_DROP, capability, 0, 0, 0) } < 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::EINVAL) {
                return Err(error);
            }
        }
        Ok(())
    }

    fn clear_capability_sets() -> io::Result<()> {
        let header = CapabilityHeader {
            version: 0x2008_0522,
            pid: 0,
        };
        let data = [
            CapabilityData {
                effective: 0,
                permitted: 0,
                inheritable: 0,
            },
            CapabilityData {
                effective: 0,
                permitted: 0,
                inheritable: 0,
            },
        ];
        // SAFETY: capset receives the Linux v3 header and two initialized data records.
        if unsafe { libc::syscall(libc::SYS_capset, &header, data.as_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn drop_to_invoking_user() -> io::Result<()> {
        let uid = unsafe { libc::getuid() };
        let gid = unsafe { libc::getgid() };
        if unsafe { libc::geteuid() } == uid && unsafe { libc::getegid() } == gid {
            return Ok(());
        }
        // Keep the caller's supplementary groups, but remove every saved root ID.
        // SAFETY: IDs came directly from the kernel for this process.
        if unsafe { libc::setresgid(gid, gid, gid) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: same kernel-provided identity contract as setresgid.
        if unsafe { libc::setresuid(uid, uid, uid) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn restrict_workspace_root_capabilities() -> io::Result<()> {
        // Filesystem administration remains available through authenticated
        // setuid root, while authority over host namespaces, devices, kernel,
        // boot, tracing, and networking is permanently outside the Workspace.
        for capability in [
            CAP_SYS_ADMIN,
            CAP_SYS_BOOT,
            CAP_SYS_MODULE,
            CAP_SYS_PTRACE,
            CAP_SYS_RAWIO,
            CAP_NET_ADMIN,
            CAP_NET_RAW,
            CAP_MKNOD,
            CAP_SYS_TIME,
            CAP_SETPCAP,
        ] {
            drop_bounding_capability(capability)?;
        }
        Ok(())
    }

    fn set_no_new_privileges() -> io::Result<()> {
        // SAFETY: PR_SET_NO_NEW_PRIVS accepts arg2=1 and zero for unused arguments.
        if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use outpost_platform::{WorkspaceId, WorkspacePolicy};

        #[test]
        #[ignore = "requires root in a disposable Linux VM; child namespaces only"]
        fn native_creation_os_controls() {
            assert_eq!(unsafe { libc::geteuid() }, 0);
            for case in [
                "allowed",
                "accounts",
                "packages",
                "configuration",
                "devices",
                "root-blocked",
            ] {
                let status = Command::new(env::current_exe().unwrap())
                    .args([
                        "isolation::linux::tests::native_creation_os_control_child",
                        "--exact",
                        "--ignored",
                        "--test-threads=1",
                        "--nocapture",
                    ])
                    .env("OUTPOST_OS_CONTROL_CASE", case)
                    .status()
                    .unwrap();
                assert!(status.success(), "OS control probe failed: {case}");
            }
        }

        #[test]
        #[ignore = "child of native_creation_os_controls"]
        fn native_creation_os_control_child() {
            let case = env::var("OUTPOST_OS_CONTROL_CASE")
                .expect("run through native_creation_os_controls");
            assert_eq!(unsafe { libc::geteuid() }, 0);
            // Each probe runs in its own subprocess. apply() creates a private
            // mount namespace before changing mounts; no host files are written.
            let mut policy = WorkspacePolicy::new(WorkspaceId::new(7).unwrap());
            let denied = match case.as_str() {
                "accounts" => vec![WorkspaceCapability::AccountManagement],
                "packages" => vec![WorkspaceCapability::SoftwareInstall],
                "configuration" => vec![WorkspaceCapability::SystemConfiguration],
                "persistence" => vec![WorkspaceCapability::PersistentStorage],
                "devices" => vec![
                    WorkspaceCapability::Camera,
                    WorkspaceCapability::Microphone,
                    WorkspaceCapability::Usb,
                ],
                _ => vec![],
            };
            for capability in denied {
                policy = policy.with_capability_disabled(capability);
            }
            policy = policy.with_root_access(if case == "root-blocked" {
                super::super::RootAccess::Blocked
            } else {
                super::super::RootAccess::Allowed
            });
            let policy = policy.seal().unwrap();
            let plan = IsolationPlan::from_policy(&policy).unwrap();
            apply(plan, 7, &[]).unwrap();
            let paths: &[&str] = match case.as_str() {
                "accounts" => &["/etc/passwd", "/etc/group"],
                "packages" => &["/usr/bin/true"],
                "configuration" => &["/etc/hostname"],
                "allowed" => &["/etc/passwd", "/usr/bin/true"],
                _ => &[],
            };
            for path in paths {
                // O_WRONLY without truncate/create or write: tests the boundary
                // without changing account databases, packages or configuration.
                let result = fs::OpenOptions::new().write(true).open(path);
                if case == "allowed" {
                    assert!(result.is_ok(), "allowed open: {path}");
                } else {
                    assert_eq!(
                        result.err().unwrap().raw_os_error(),
                        Some(libc::EROFS),
                        "read-only boundary: {path}"
                    );
                }
            }
            if case == "devices" {
                assert!(!Path::new("/dev/snd").exists());
                assert!(!Path::new("/dev/bus/usb").exists());
                assert!(!fs::read_dir("/dev").unwrap().any(|entry| {
                    entry
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .starts_with("video")
                }));
            }
            if case == "persistence" {
                let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap();
                assert!(
                    mounts
                        .lines()
                        .any(|line| line.contains(" / / ") && line.contains(" - overlay "))
                );
            }
            finalize_privileges(plan).unwrap();
            if case == "root-blocked" {
                assert_eq!(
                    unsafe { libc::prctl(libc::PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0) },
                    1
                );
            }
        }

        #[test]
        fn read_only_and_read_write_share_attributes_are_closed() {
            assert_eq!(
                share_mount_attributes(ShareAccess::ReadOnly),
                (
                    MOUNT_ATTR_RDONLY | MOUNT_ATTR_NOSUID | MOUNT_ATTR_NODEV | MOUNT_ATTR_NOEXEC,
                    0
                )
            );
            assert_eq!(
                share_mount_attributes(ShareAccess::ReadWrite),
                (MOUNT_ATTR_NOSUID | MOUNT_ATTR_NODEV, MOUNT_ATTR_RDONLY)
            );
        }

        #[test]
        fn system_bus_proxy_allows_only_services_backed_by_enabled_capabilities() {
            let policy = WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
                .with_capability_disabled(WorkspaceCapability::AccountManagement)
                .with_capability_disabled(WorkspaceCapability::PowerActions)
                .with_capability_disabled(WorkspaceCapability::SoftwareInstall)
                .with_capability_disabled(WorkspaceCapability::SoftwareUpdate)
                .seal()
                .unwrap();
            let arguments = system_bus_proxy_arguments(&policy);
            assert!(!arguments.iter().any(|value| value.contains("Accounts")));
            assert!(!arguments.iter().any(|value| value.contains("login1")));
            assert!(!arguments.iter().any(|value| value.contains("PackageKit")));
            assert!(
                arguments
                    .iter()
                    .any(|value| value.contains("NetworkManager"))
            );
            assert!(arguments.iter().any(|value| value.contains("systemd1")));
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::{
    SystemBusProxy, apply, finalize_privileges, fork_pid_namespace_child, prepare_system_bus_proxy,
    wait_for_namespace_child,
};

#[cfg(not(target_os = "linux"))]
pub struct SystemBusProxy;

#[cfg(not(target_os = "linux"))]
impl SystemBusProxy {
    pub fn pid(&self) -> u32 {
        unreachable!("system-bus proxy requires Linux")
    }

    pub fn address(&self) -> &'static str {
        unreachable!("system-bus proxy requires Linux")
    }
}

#[cfg(not(target_os = "linux"))]
pub fn apply(_plan: IsolationPlan, _workspace: u32, _shares: &[FolderShare]) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Workspace isolation requires Linux",
    ))
}

#[cfg(not(target_os = "linux"))]
pub fn finalize_privileges(_plan: IsolationPlan) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Workspace isolation requires Linux",
    ))
}

#[cfg(not(target_os = "linux"))]
pub fn prepare_system_bus_proxy(
    _plan: IsolationPlan,
    _policy: &SealedWorkspacePolicy,
) -> io::Result<Option<SystemBusProxy>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Workspace system-bus policy requires Linux",
    ))
}

#[cfg(not(target_os = "linux"))]
pub fn fork_pid_namespace_child(_enabled: bool) -> io::Result<Option<i32>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Workspace isolation requires Linux",
    ))
}

#[cfg(not(target_os = "linux"))]
pub fn wait_for_namespace_child(_pid: i32) -> io::Result<i32> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Workspace isolation requires Linux",
    ))
}

#[cfg(test)]
mod tests {
    use outpost_platform::{
        NetworkAccess, RootAccess, WorkspaceCapability, WorkspaceId, WorkspacePolicy,
        WorkspaceProfile,
    };

    use super::*;

    fn policy(
        profile: WorkspaceProfile,
        root: RootAccess,
        network: NetworkAccess,
    ) -> SealedWorkspacePolicy {
        WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
            .with_profile(profile)
            .with_root_access(root)
            .with_network_access(network)
            .seal()
            .unwrap()
    }

    fn policy_with_disabled_capabilities(
        profile: WorkspaceProfile,
        capabilities: impl IntoIterator<Item = WorkspaceCapability>,
    ) -> SealedWorkspacePolicy {
        capabilities
            .into_iter()
            .fold(
                WorkspacePolicy::new(WorkspaceId::new(1).unwrap()).with_profile(profile),
                WorkspacePolicy::with_capability_disabled,
            )
            .seal()
            .unwrap()
    }

    #[test]
    fn host_default_uses_only_irreversible_privilege_blocking() {
        let plan = IsolationPlan::from_policy(&policy(
            WorkspaceProfile::HostAccess,
            RootAccess::Blocked,
            NetworkAccess::Enabled,
        ))
        .unwrap();
        assert!(plan.no_new_privileges);
        assert!(!plan.user_namespace);
        assert!(!plan.mount_namespace);
        assert!(!plan.private_devices);
        assert!(!plan.network_namespace);
        assert!(!plan.host_filesystem_read_only);
        assert!(plan.camera_access);
        assert!(plan.microphone_access);
        assert!(plan.usb_access);
        assert!(plan.persistent_storage);
        assert!(plan.account_management);
        assert!(plan.system_configuration);
        assert!(plan.software_management);
    }

    #[test]
    fn disposable_profiles_receive_private_process_and_writable_boundaries() {
        for profile in [WorkspaceProfile::Ephemeral, WorkspaceProfile::Sandboxed] {
            let plan = IsolationPlan::from_policy(&policy(
                profile,
                RootAccess::Blocked,
                NetworkAccess::Disabled,
            ))
            .unwrap();
            assert!(!plan.user_namespace);
            assert!(plan.mount_namespace);
            assert!(plan.private_devices);
            assert!(plan.pid_namespace);
            assert!(plan.ipc_namespace);
            assert!(plan.uts_namespace);
            assert!(plan.network_namespace);
            assert_eq!(
                plan.host_filesystem_read_only,
                profile == WorkspaceProfile::Sandboxed
            );
            assert_eq!(
                plan.full_root_overlay,
                profile == WorkspaceProfile::Ephemeral
            );
            assert!(plan.private_writable_paths);
            assert!(plan.no_new_privileges);
        }
    }

    #[test]
    fn broker_and_root_network_combinations_are_explicit() {
        let sandboxed = IsolationPlan::from_policy(&policy(
            WorkspaceProfile::Sandboxed,
            RootAccess::Blocked,
            NetworkAccess::Enabled,
        ))
        .unwrap();
        assert!(sandboxed.network_namespace);
        assert!(sandboxed.network_broker);
        let host_root_airgap = IsolationPlan::from_policy(&policy(
            WorkspaceProfile::HostAccess,
            RootAccess::Allowed,
            NetworkAccess::Disabled,
        ))
        .unwrap();
        assert!(host_root_airgap.network_namespace);
        assert!(!host_root_airgap.user_namespace);
        assert!(!host_root_airgap.no_new_privileges);
    }

    #[test]
    fn fuse_denial_keeps_root_blocked_and_masks_devices_in_every_profile() {
        for profile in [
            WorkspaceProfile::HostAccess,
            WorkspaceProfile::Sandboxed,
            WorkspaceProfile::Ephemeral,
        ] {
            let allowed = IsolationPlan::from_policy(&policy(
                profile,
                RootAccess::Blocked,
                NetworkAccess::Disabled,
            ))
            .unwrap();
            assert!(allowed.fuse_access);
            let denied = IsolationPlan::from_policy(&policy_with_disabled_capabilities(
                profile,
                [WorkspaceCapability::Fuse],
            ))
            .unwrap();
            assert!(!denied.fuse_access);
            assert!(denied.private_devices);
            assert!(denied.mount_namespace);
            assert!(denied.no_new_privileges);
        }
    }

    #[test]
    fn device_restrictions_force_a_mount_boundary_for_every_profile() {
        let plan = IsolationPlan::from_policy(&policy_with_disabled_capabilities(
            WorkspaceProfile::HostAccess,
            [
                WorkspaceCapability::Camera,
                WorkspaceCapability::Microphone,
                WorkspaceCapability::Usb,
            ],
        ))
        .unwrap();
        assert!(plan.mount_namespace);
        assert!(plan.private_devices);
        assert!(!plan.camera_access);
        assert!(!plan.microphone_access);
        assert!(!plan.usb_access);
        assert!(!plan.pid_namespace);
        assert!(!plan.host_filesystem_read_only);
    }

    #[test]
    fn disabled_persistence_gives_host_access_an_ephemeral_root() {
        let plan = IsolationPlan::from_policy(&policy_with_disabled_capabilities(
            WorkspaceProfile::HostAccess,
            [WorkspaceCapability::PersistentStorage],
        ))
        .unwrap();
        assert!(plan.mount_namespace);
        assert!(plan.full_root_overlay);
        assert!(plan.private_writable_paths);
        assert!(!plan.persistent_storage);
        assert!(!plan.pid_namespace);
        assert!(!plan.host_filesystem_read_only);
    }

    #[test]
    fn system_authority_restrictions_force_a_filtered_bus_boundary() {
        let plan = IsolationPlan::from_policy(&policy_with_disabled_capabilities(
            WorkspaceProfile::HostAccess,
            [WorkspaceCapability::ServiceControl],
        ))
        .unwrap();
        assert!(plan.mount_namespace);
        assert!(plan.system_bus_proxy);
        assert!(!plan.private_writable_paths);
        assert!(!plan.full_root_overlay);
    }

    #[test]
    fn system_mutation_restrictions_force_mount_boundaries() {
        let plan = IsolationPlan::from_policy(&policy_with_disabled_capabilities(
            WorkspaceProfile::HostAccess,
            [
                WorkspaceCapability::AccountManagement,
                WorkspaceCapability::SoftwareInstall,
                WorkspaceCapability::SystemConfiguration,
            ],
        ))
        .unwrap();
        assert!(plan.mount_namespace);
        assert!(!plan.account_management);
        assert!(!plan.system_configuration);
        assert!(!plan.software_management);
    }
}
