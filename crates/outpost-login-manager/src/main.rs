#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::run()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("outpost-login-manager runs only on Linux");
    std::process::exit(1);
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        fs::{self, File, OpenOptions},
        io::{self, Read, Write},
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd},
            unix::{
                fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
                net::{UnixDatagram, UnixListener, UnixStream},
            },
        },
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        thread,
        time::Duration,
    };

    use outpost_login_manager::handoff;
    use outpost_login_manager::{
        ANSWER_LIMIT, AuthenticationBackend, AuthenticationError, AuthenticationResponse,
        DeadlineReader, LoginClockFormat, LoginManagerRequest, LoginPresentation, ManagedLogin,
        SecretBytes, Session, SystemAction,
        configuration::{
            AuthenticationMode, LoginManagerConfiguration, load_trusted_configuration,
            validate_faillock_policy,
        },
        load_system_sessions,
        pam::{
            MessageSink, PamBackend, Prompter, capture_exec_context, clear_exec_context,
            restore_exec_context,
        },
        read_answer_frame, read_login_manager_request, sanitize_display_text,
        supervisor::{
            ACTIVE_SESSION_PATH, ActiveSession, cleanup_ended_session, cleanup_recorded_session,
            cleanup_session_process_group, process_start_time, remove_active_session,
            spawn_session, terminate_recorded_process, terminate_session, write_active_session,
        },
        validate_login_background_png, write_authentication_response, write_message_frame,
        write_prompt_frame,
    };

    const SOCKET_PATH: &str = "/run/outpost/login-manager-v1.sock";
    const SESSION_DIRECTORY: &str = "/usr/share/wayland-sessions";
    const CONFIG_PATH: &str = "/etc/outpost/login-manager.conf";
    const FAILLOCK_CONFIG_PATH: &str = "/etc/security/faillock.conf";
    const PAM_SERVICE: &str = "outpost";
    const SMART_CARD_PAM_SERVICE: &str = "outpost-smartcard";
    const GREETER_PAM_SERVICE: &str = "outpost-greeter";
    const GREETER_USER: &str = "outpost-greeter";
    // Set only by root's explicit command line in an opt-in test build.
    static HEADLESS_TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    fn headless_test() -> bool {
        HEADLESS_TEST.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn accepts_headless_flag(argument_count: usize) -> bool {
        cfg!(feature = "test-headless") && argument_count == 2
    }

    fn login_tty() -> &'static str {
        if headless_test() { "" } else { "tty1" }
    }
    const DEFAULT_LOGIN_BACKGROUND_PATH: &str = "/usr/share/outpost/backgrounds/aurora-fold.png";
    const USER_LOGIN_BACKGROUND_DIRECTORY: &str = "/var/lib/outpost";
    const USER_LOGIN_BACKGROUND_PATH: &str = "/var/lib/outpost/login-background.user.png";
    const USER_LOGIN_PRESENTATION_PATH: &str = "/var/lib/outpost/login-presentation.user.conf";

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        if unsafe { libc::geteuid() } != 0 {
            return Err("OLM must run as root".into());
        }
        match std::env::args().nth(1).as_deref() {
            Some("--test-headless") if accepts_headless_flag(std::env::args().len()) => {
                HEADLESS_TEST.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            Some("--stop-session") => {
                cleanup_recorded_session(Path::new(ACTIVE_SESSION_PATH))?;
                return Ok(());
            }
            Some("--prepare-sleep") => {
                return outpost_login_manager::sleep::prepare().map_err(Into::into);
            }
            Some(_) => return Err("unknown login-manager argument".into()),
            None => {}
        }
        fs::create_dir_all("/run/outpost")?;
        if let Err(error) = outpost_login_manager::sleep::capture_default() {
            log_event("sleep-default-unavailable", &error.to_string());
        }
        remove_socket()?;
        match cleanup_recorded_session(Path::new(ACTIVE_SESSION_PATH)) {
            Ok(Some(record)) => log_event(
                "stale-session-cleaned",
                &format!("pid={} uid={}", record.pid, record.uid),
            ),
            Ok(None) => {}
            Err(error) => log_event(
                "session-cleanup-warning",
                &format!("class=stale-record error={error}"),
            ),
        }
        let configuration = load_trusted_configuration(Path::new(CONFIG_PATH))?;
        initialize_login_background(&configuration)?;
        if let Some(maximum) = configuration.authentication.maximum_failed_attempts {
            validate_faillock_policy(Path::new(FAILLOCK_CONFIG_PATH), maximum)?;
        }
        let mut sessions = load_system_sessions(Path::new(SESSION_DIRECTORY))?;
        if headless_test() {
            sessions.retain(|session| session.id == "outpost");
            for session in &mut sessions {
                session
                    .command
                    .extend(["--test-headless".into(), "1280x800".into()]);
            }
        }
        if sessions.is_empty() {
            return Err("no trusted Wayland sessions are installed".into());
        }
        let default_session = configured_default_session(&configuration, &sessions);
        log_event(
            "manager-started",
            &format!(
                "default_session={default_session} selinux_transition={}",
                if configuration.selinux.is_requested() {
                    "administrator"
                } else {
                    "mapping"
                }
            ),
        );

        loop {
            match login_cycle(&sessions, &default_session, &configuration) {
                Ok(()) => log_event("cycle-complete", "reason=session-exited"),
                Err(error) => {
                    log_event("cycle-failed", &format!("class=runtime error={error}"));
                    thread::sleep(Duration::from_secs(1));
                }
            }
        }
    }

    fn login_cycle(
        sessions: &[Session],
        default_session: &str,
        configuration: &LoginManagerConfiguration,
    ) -> io::Result<()> {
        let reserved_console = if headless_test() {
            None
        } else {
            reserve_user_console()
                .map_err(|error| {
                    log_event(
                        "branding-handoff",
                        &format!("console=fallback error={error}"),
                    );
                    error
                })
                .ok()
        };
        let user_tty = reserved_console
            .as_ref()
            .map(|(_, name)| name.as_str())
            .unwrap_or(login_tty());
        let handoff_token = format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        for index in 0..4 {
            let _ = fs::remove_file(handoff::frame_path(Path::new(handoff::IMAGE), index));
        }
        let empty = SecretBytes::new(Vec::new()).map_err(io::Error::other)?;
        let mut greeter_backend =
            PamBackend::new(GREETER_PAM_SERVICE, login_tty(), "outpost-greeter")
                .map_err(io::Error::other)?;
        let greeter_login = greeter_backend
            .authenticate(GREETER_USER, &empty)
            .map_err(io::Error::other)?;
        let branding_source = PathBuf::from(format!(
            "/run/user/{}/{}",
            greeter_login.identity().uid,
            handoff::SOURCE_NAME
        ));
        for index in 0..4 {
            let _ = fs::remove_file(handoff::frame_path(&branding_source, index));
        }
        let socket = bind_socket(greeter_login.identity().uid, greeter_login.identity().gid)?;
        socket.set_nonblocking(true)?;
        let saved_presentation = load_user_login_presentation();
        let presentation = effective_login_presentation(configuration, &saved_presentation);
        let greeter_session =
            greeter_command(sessions, default_session, configuration, &presentation);
        let greeter = spawn_greeter_worker(&greeter_session, greeter_login)?;
        log_event(
            "greeter-started",
            &format!("pid={} uid={}", greeter.pid, greeter.uid),
        );

        let (session, login, mut stream, requested_presentation) = loop {
            let stream = match socket.accept() {
                Ok((stream, _)) => stream,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if let Some(status) = worker_try_wait(greeter.pid)? {
                        return Err(io::Error::other(format!(
                            "greeter exited before authentication: {status}"
                        )));
                    }
                    thread::sleep(Duration::from_millis(40));
                    continue;
                }
                Err(error) => return Err(error),
            };
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            let request = match read_login_manager_request(&stream) {
                Ok(LoginManagerRequest::Authenticate(request)) => request,
                Ok(LoginManagerRequest::SystemAction(action)) => {
                    if !configuration.authentication.power_actions {
                        log_event("system-action-rejected", "reason=administrator-disabled");
                        continue;
                    }
                    log_event("system-action-requested", system_action_name(action));
                    perform_system_action(action)?;
                    continue;
                }
                Ok(LoginManagerRequest::SetLoginBackground(_)) => {
                    log_event(
                        "login-background-rejected",
                        "reason=unauthenticated-session",
                    );
                    let mut stream = stream;
                    write_authentication_response(&mut stream, AuthenticationResponse::Denied)?;
                    continue;
                }
                Err(error) => {
                    log_event(
                        "authentication-rejected",
                        &format!("reason=protocol error={error}"),
                    );
                    let mut stream = stream;
                    let _ =
                        write_authentication_response(&mut stream, AuthenticationResponse::Failed);
                    continue;
                }
            };
            let Some(session) = sessions
                .iter()
                .find(|session| session.id == request.session)
            else {
                log_event("authentication-rejected", "reason=session-unavailable");
                let mut stream = stream;
                write_authentication_response(&mut stream, AuthenticationResponse::Denied)?;
                continue;
            };
            let pam_service = match configuration.authentication.mode {
                AuthenticationMode::Password => PAM_SERVICE,
                AuthenticationMode::SmartCardOnly => SMART_CARD_PAM_SERVICE,
            };
            let mut backend = PamBackend::new(
                pam_service,
                if session.id == "outpost" {
                    user_tty
                } else {
                    login_tty()
                },
                &session.id,
            )
            .map_err(io::Error::other)?
            .with_selinux_transition(configuration.selinux.clone());
            if session.id == "outpost" && reserved_console.is_some() {
                backend = backend.with_session_environment(handoff::TOKEN_ENV, &handoff_token);
            }
            if let Some(banner) = &configuration.authentication.banner {
                backend = backend.with_session_environment("OUTPOST_LOGIN_BANNER", banner);
            }
            if configuration.authentication.mode == AuthenticationMode::SmartCardOnly {
                backend = backend.with_session_environment("OUTPOST_LOGIN_SMART_CARD_ONLY", "1");
            }
            if configuration.authentication.require_screen_lock {
                backend = backend.with_session_environment("OUTPOST_REQUIRE_SCREEN_LOCK", "1");
                backend = backend.with_session_environment(
                    "OUTPOST_LOCK_IDLE_SECONDS",
                    configuration
                        .authentication
                        .screen_lock_idle_seconds
                        .to_string(),
                );
            }
            if let Some(background) = effective_login_background(configuration) {
                backend = backend.with_session_environment(
                    "OUTPOST_LOGIN_BACKGROUND",
                    background.to_string_lossy(),
                );
            }
            if configuration.background_locked {
                backend = backend.with_session_environment("OUTPOST_LOGIN_BACKGROUND_LOCKED", "1");
            }
            if let Some(background) =
                requested_overview_background(configuration, request.presentation.as_ref())
            {
                backend = backend
                    .with_session_environment("OUTPOST_INITIAL_OVERVIEW_BACKGROUND", background);
            }
            let requested_presentation = request.presentation.clone();
            // Prompts and messages are answered on clones of the request
            // stream; the long limit covers a user typing a new password at
            // the greeter.
            stream.set_write_timeout(Some(Duration::from_secs(5)))?;
            let mut prompt_stream = stream.try_clone()?;
            let mut prompt_count = 0_u32;
            let prompter: Prompter = Box::new(move |question| {
                prompt_count += 1;
                let question = sanitize_display_text(question);
                write_prompt_frame(&mut prompt_stream, prompt_count, &question)?;
                prompt_stream.flush()?;
                let reader = DeadlineReader::new(&prompt_stream, ANSWER_LIMIT);
                read_answer_frame(reader, prompt_count)
            });
            backend = backend.with_prompter(prompter);
            let mut message_stream = stream.try_clone()?;
            let sink: MessageSink = Box::new(move |error, text| {
                let text = sanitize_display_text(text);
                let _ = write_message_frame(&mut message_stream, error, &text);
                let _ = message_stream.flush();
            });
            backend = backend.with_message_sink(sink);
            let login = backend.authenticate(&request.username, &request.password);
            drop(request.password);
            match login {
                Ok(login) => break (session, login, stream, requested_presentation),
                Err(error) => {
                    log_authentication_denial(error);
                    let mut stream = stream;
                    // The login screen may have closed the connection to end a question.
                    let _ =
                        write_authentication_response(&mut stream, AuthenticationResponse::Denied);
                }
            }
        };

        if let Some(requested) = requested_presentation {
            if let Err(error) = persist_authenticated_login_presentation(
                &requested,
                &saved_presentation,
                configuration,
            ) {
                log_event(
                    "login-presentation-rejected",
                    &format!("reason=persistence error={error}"),
                );
            } else {
                log_event(
                    "login-presentation-updated",
                    &format!("uid={}", login.identity().uid),
                );
            }
        }

        write_authentication_response(&mut stream, AuthenticationResponse::Accepted)?;
        log_event(
            "authentication-accepted",
            &format!("uid={} session={}", login.identity().uid, session.id),
        );
        // The greeter prepares branding while the sign-in form is displayed.
        // Never hold authenticated session startup for an animation cycle.
        let mut branding = false;
        for index in 0..4 {
            if let Ok(bytes) =
                handoff::read_image(&handoff::frame_path(&branding_source, index), greeter.uid)
            {
                let published = handoff::publish_frame(&bytes, index).is_ok();
                branding |= index == 0 && published;
            }
        }
        log_event(
            "branding-handoff",
            if branding {
                "frame=ready"
            } else {
                "frame=unavailable"
            },
        );
        drop(stream);
        drop(socket);
        let _ = fs::remove_file(SOCKET_PATH);
        // Outpost can acknowledge its first presented desktop frame. Keep the old
        // compositor alive (but seat-paused) until then, retaining its scanout.
        let retained_greeter = if session.id == "outpost" && reserved_console.is_some() {
            Some(greeter)
        } else {
            stop_greeter_worker(greeter)?;
            None
        };
        let unlock_socket = bind_socket(login.identity().uid, login.identity().gid)?;
        unlock_socket.set_nonblocking(true)?;
        run_authenticated_session(
            session,
            login,
            unlock_socket,
            configuration,
            retained_greeter,
            &handoff_token,
        )
    }

    struct GreeterWorker {
        pid: i32,
        uid: u32,
        stop: OwnedFd,
    }

    fn spawn_greeter_worker(
        session: &Session,
        mut login: impl ManagedLogin,
    ) -> io::Result<GreeterWorker> {
        let uid = login.identity().uid;
        let mut pipe = [0; 2];
        // SAFETY: pipe receives two initialized descriptors on success.
        if unsafe { libc::pipe2(pipe.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the descriptors were just created and have unique owners.
        let read_stop = unsafe { OwnedFd::from_raw_fd(pipe[0]) };
        // SAFETY: the descriptors were just created and have unique owners.
        let write_stop = unsafe { OwnedFd::from_raw_fd(pipe[1]) };
        let manager_pid = i32::try_from(std::process::id())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid manager PID"))?;
        // SAFETY: OLM is single-threaded and the child exits after explicit cleanup.
        let worker_pid = unsafe { libc::fork() };
        if worker_pid < 0 {
            return Err(io::Error::last_os_error());
        }
        if worker_pid == 0 {
            drop(write_stop);
            // SAFETY: the child must terminate when its manager exits.
            let armed = unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) } == 0
                && unsafe { libc::getppid() } == manager_pid;
            let result = if armed {
                greeter_worker(session, &mut login, read_stop)
            } else {
                Err(io::Error::other("login manager exited"))
            };
            if let Err(error) = &result {
                log_event("greeter-worker-failed", &format!("error={error}"));
            }
            // SAFETY: no manager-side destructors may run in the fork child.
            unsafe { libc::_exit(if result.is_ok() { 0 } else { 1 }) };
        }
        drop(read_stop);
        drop(login);
        Ok(GreeterWorker {
            pid: worker_pid,
            uid,
            stop: write_stop,
        })
    }

    fn greeter_worker(
        session: &Session,
        login: &mut impl ManagedLogin,
        stop: OwnedFd,
    ) -> io::Result<()> {
        use std::io::Read;
        login.open().map_err(io::Error::other)?;
        let _graphical_console = activate_graphical_session(login)?;
        let mut child = spawn_session(session, login.identity())?;
        let mut byte = [0_u8; 1];
        // The manager closes or writes this pipe only after accepted auth.
        let mut stop = std::fs::File::from(stop);
        let _ = stop.read(&mut byte);
        let _status = terminate_session(&mut child)?;
        login.close().map_err(io::Error::other)?;
        Ok(())
    }

    fn worker_try_wait(pid: i32) -> io::Result<Option<std::process::ExitStatus>> {
        use std::os::unix::process::ExitStatusExt;
        let mut status = 0;
        // SAFETY: pid identifies the direct worker child.
        let waited = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
        match waited {
            0 => Ok(None),
            value if value == pid => Ok(Some(std::process::ExitStatus::from_raw(status))),
            _ => Err(io::Error::last_os_error()),
        }
    }

    fn stop_greeter_worker(greeter: GreeterWorker) -> io::Result<()> {
        use std::io::Write;
        let mut stop = std::fs::File::from(greeter.stop);
        stop.write_all(&[1])?;
        drop(stop);
        let mut status = 0;
        // SAFETY: greeter.pid identifies the direct worker child.
        if unsafe { libc::waitpid(greeter.pid, &mut status, 0) } != greeter.pid {
            return Err(io::Error::last_os_error());
        }
        (libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0)
            .then_some(())
            .ok_or_else(|| io::Error::other("greeter worker failed during shutdown"))
    }

    fn run_authenticated_session(
        session: &Session,
        login: impl ManagedLogin,
        unlock_socket: UnixListener,
        configuration: &LoginManagerConfiguration,
        mut retained_greeter: Option<GreeterWorker>,
        handoff_token: &str,
    ) -> io::Result<()> {
        // An inherited, private datagram transfers cleanup ownership even if
        // logind kills the PAM worker before its normal teardown. CLOEXEC keeps
        // application descendants from retaining this channel.
        let (manager_record, worker_record) = UnixDatagram::pair()?;
        manager_record.set_nonblocking(true)?;
        let username = login.identity().username.clone();
        let login_uid = login.identity().uid;
        let session_id = session.id.clone();
        let mut login = login;
        let manager_pid = i32::try_from(std::process::id())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid manager PID"))?;
        // SAFETY: OLM is single-threaded. The child becomes the dedicated PAM
        // and logind session leader and exits without returning to the manager
        // loop; the parent only waits for that worker.
        let worker_pid = unsafe { libc::fork() };
        if worker_pid < 0 {
            return Err(io::Error::last_os_error());
        }
        if worker_pid == 0 {
            drop(unlock_socket);
            // SAFETY: the child has a single manager parent and must not outlive it.
            let armed = unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) } == 0
                && unsafe { libc::getppid() } == manager_pid;
            if !armed {
                // SAFETY: no parent-side destructors may run in the fork child.
                unsafe { libc::_exit(1) };
            }
            drop(manager_record);
            let result = session_worker(session, &mut login, &worker_record);
            if let Err(error) = &result {
                log_event("session-worker-failed", &format!("error={error}"));
            }
            // SAFETY: the PAM worker has completed all explicit cleanup and
            // must not re-enter the root manager loop.
            unsafe { libc::_exit(if result.is_ok() { 0 } else { 1 }) };
        }

        // The fork child owns its private copy of the PAM handle. Ending the
        // unopened parent copy releases manager-side PAM storage without
        // affecting the child session lifecycle.
        drop(login);
        drop(worker_record);

        let handoff_deadline = std::time::Instant::now() + Duration::from_secs(10);
        let ready_path = PathBuf::from(format!("/run/user/{login_uid}/{}", handoff::READY_NAME));
        let mut status = 0;
        loop {
            if retained_greeter.is_some()
                && (handoff::is_ready(&ready_path, handoff_token)
                    || std::time::Instant::now() >= handoff_deadline)
            {
                log_event(
                    "branding-handoff",
                    if handoff::is_ready(&ready_path, handoff_token) {
                        "desktop=presented"
                    } else {
                        "desktop=timeout"
                    },
                );
                if let Some(greeter) = retained_greeter.take() {
                    stop_greeter_worker(greeter)?;
                }
            }
            // SAFETY: worker_pid is the direct child created above.
            let waited = unsafe { libc::waitpid(worker_pid, &mut status, libc::WNOHANG) };
            if waited == worker_pid {
                break;
            }
            if waited == 0 {
                service_unlock_requests(
                    &unlock_socket,
                    &username,
                    &session_id,
                    configuration,
                    login_uid,
                )?;
                thread::sleep(Duration::from_millis(40));
                continue;
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
        loop {
            let mut bytes = [0u8; 18];
            match manager_record.recv(&mut bytes) {
                Ok(17) => {
                    let record = ActiveSession {
                        pid: u32::from_ne_bytes(bytes[1..5].try_into().unwrap()),
                        uid: u32::from_ne_bytes(bytes[5..9].try_into().unwrap()),
                        start_time: u64::from_ne_bytes(bytes[9..17].try_into().unwrap()),
                    };
                    match bytes[0] {
                        0 => terminate_recorded_process(&record)?,
                        1 => cleanup_ended_session(Path::new(ACTIVE_SESSION_PATH), &record)?,
                        _ => return Err(io::Error::other("invalid worker child kind")),
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error),
                Ok(_) => return Err(io::Error::other("invalid worker child identity")),
            }
        }
        if let Some(greeter) = retained_greeter.take() {
            stop_greeter_worker(greeter)?;
        }
        for index in 0..4 {
            let _ = fs::remove_file(handoff::frame_path(Path::new(handoff::IMAGE), index));
        }
        drop(unlock_socket);
        remove_socket()?;
        if libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0 {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "authenticated session worker ended: exit={:?} signal={:?}",
                libc::WIFEXITED(status).then(|| libc::WEXITSTATUS(status)),
                libc::WIFSIGNALED(status).then(|| libc::WTERMSIG(status)),
            )))
        }
    }

    fn service_unlock_requests(
        socket: &UnixListener,
        username: &str,
        session_id: &str,
        configuration: &LoginManagerConfiguration,
        authenticated_uid: u32,
    ) -> io::Result<()> {
        loop {
            let (mut stream, _) = match socket.accept() {
                Ok(connection) => connection,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) => return Err(error),
            };
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            if peer_uid(&stream)? != authenticated_uid {
                answer(&mut stream, AuthenticationResponse::Denied);
                log_event("session-request-rejected", "reason=peer-identity");
                continue;
            }
            let request = match read_login_manager_request(&stream) {
                Ok(request) => request,
                Err(_) => {
                    answer(&mut stream, AuthenticationResponse::Failed);
                    continue;
                }
            };
            if let LoginManagerRequest::SetLoginBackground(png) = request {
                if configuration.background_locked {
                    answer(&mut stream, AuthenticationResponse::Denied);
                    log_event("login-background-rejected", "reason=administrator-lock");
                } else {
                    match install_user_login_background(&png) {
                        Ok((width, height)) => {
                            answer(&mut stream, AuthenticationResponse::Accepted);
                            log_event(
                                "login-background-updated",
                                &format!("uid={authenticated_uid} width={width} height={height}"),
                            );
                        }
                        Err(error) => {
                            answer(&mut stream, AuthenticationResponse::Failed);
                            log_event(
                                "login-background-rejected",
                                &format!("reason=validation error={error}"),
                            );
                        }
                    }
                }
                continue;
            }
            let LoginManagerRequest::Authenticate(request) = request else {
                answer(&mut stream, AuthenticationResponse::Failed);
                continue;
            };
            if request.username != username || request.session != session_id {
                drop(request.password);
                answer(&mut stream, AuthenticationResponse::Denied);
                log_event("unlock-rejected", "reason=identity-mismatch");
                continue;
            }
            let pam_service = match configuration.authentication.mode {
                AuthenticationMode::Password => PAM_SERVICE,
                AuthenticationMode::SmartCardOnly => SMART_CARD_PAM_SERVICE,
            };
            let mut backend = PamBackend::new(pam_service, login_tty(), session_id)
                .map_err(io::Error::other)?
                .with_selinux_transition(configuration.selinux.clone());
            let result = backend.authenticate(username, &request.password);
            drop(request.password);
            match result {
                Ok(login) => {
                    drop(login);
                    answer(&mut stream, AuthenticationResponse::Accepted);
                    log_event("unlock-accepted", &format!("session={session_id}"));
                }
                Err(error) => {
                    log_authentication_denial(error);
                    answer(&mut stream, AuthenticationResponse::Denied);
                }
            }
        }
    }

    /// The program that asked may be gone before its answer, whatever it asked
    /// for. The unlock form is, after a click on Restart or Power. The session goes on.
    fn answer(stream: &mut UnixStream, response: AuthenticationResponse) {
        if let Err(error) = write_authentication_response(stream, response.clone()) {
            log_event(
                "answer-not-delivered",
                &format!("answer={response:?} error={error}"),
            );
        }
    }

    fn reserve_user_console() -> io::Result<(GraphicalConsole, String)> {
        let console = File::open("/dev/tty0")?;
        let mut number: libc::c_int = 0;
        // VT_OPENQRY selects an unused VT; opening it reserves it while both
        // greeter and authenticated logind sessions coexist.
        if unsafe { libc::ioctl(console.as_raw_fd(), 0x5600, &mut number) } < 0 {
            return Err(io::Error::last_os_error());
        }
        if !(2..=63).contains(&number) {
            return Err(io::Error::other("no free login VT"));
        }
        let name = format!("tty{number}");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!("/dev/{name}"))?;
        Ok((GraphicalConsole(file), name))
    }

    struct GraphicalConsole(File);
    impl Drop for GraphicalConsole {
        fn drop(&mut self) {
            // Restore the reserved terminal on errors and normal session exit.
            unsafe {
                libc::ioctl(self.0.as_raw_fd(), 0x4b3a, 0);
            }
        }
    }

    fn activate_graphical_session(
        login: &impl ManagedLogin,
    ) -> io::Result<Option<GraphicalConsole>> {
        let environment = &login.identity().environment;
        let id = environment
            .get("XDG_SESSION_ID")
            .ok_or_else(|| io::Error::other("missing login session ID"))?;
        // A virtual output has no VT to activate. PAM/logind still opened the
        // real session; OLM's PID/start-time record and launcher checks remain.
        if headless_test() {
            return Ok(None);
        }
        let number = environment
            .get("XDG_VTNR")
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|n| (1..=63).contains(n))
            .ok_or_else(|| io::Error::other("invalid login VT"))?;
        let console = OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!("/dev/tty{number}"))?;
        // Prevent fbcon painting a text console between the two branded scanouts.
        // The new compositor takes normal logind/libseat ownership immediately.
        if unsafe { libc::ioctl(console.as_raw_fd(), 0x4b3a, 1) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let console = GraphicalConsole(console);
        let status = Command::new("loginctl").args(["activate", id]).status()?;
        if !status.success() {
            return Err(io::Error::other("could not activate login session"));
        }
        Ok(Some(console))
    }

    fn register_cleanup(socket: &UnixDatagram, kind: u8, record: &ActiveSession) -> io::Result<()> {
        let mut bytes = [0u8; 17];
        bytes[0] = kind;
        bytes[1..5].copy_from_slice(&record.pid.to_ne_bytes());
        bytes[5..9].copy_from_slice(&record.uid.to_ne_bytes());
        bytes[9..17].copy_from_slice(&record.start_time.to_ne_bytes());
        socket.send(&bytes)?;
        Ok(())
    }

    fn session_worker(
        session: &Session,
        login: &mut impl ManagedLogin,
        manager_record: &UnixDatagram,
    ) -> io::Result<()> {
        login.open().map_err(io::Error::other)?;
        log_event(
            "session-seat",
            &format!(
                "id={:?} runtime={:?} seat={:?} vt={:?}",
                login.identity().environment.get("XDG_SESSION_ID"),
                login.identity().environment.get("XDG_RUNTIME_DIR"),
                login.identity().environment.get("XDG_SEAT"),
                login.identity().environment.get("XDG_VTNR")
            ),
        );
        let _graphical_console = if login
            .identity()
            .environment
            .contains_key(handoff::TOKEN_ENV)
        {
            activate_graphical_session(login)?
        } else {
            None
        };
        let exec_context = capture_exec_context()?;
        clear_exec_context()?;
        let mut broker = spawn_network_broker(login.identity().uid)?;
        register_cleanup(
            manager_record,
            0,
            &ActiveSession {
                pid: broker.id(),
                uid: 0,
                start_time: process_start_time(broker.id())?,
            },
        )?;
        if let Some(context) = &exec_context
            && let Err(error) = restore_exec_context(context)
        {
            terminate_child(&mut broker);
            return Err(error);
        }
        let mut child = match spawn_session(session, login.identity()) {
            Ok(child) => child,
            Err(error) => {
                terminate_child(&mut broker);
                return Err(error);
            }
        };
        if let Err(error) = clear_exec_context() {
            let _ = terminate_session(&mut child);
            terminate_child(&mut broker);
            return Err(error);
        }
        let record = ActiveSession {
            pid: child.id(),
            uid: login.identity().uid,
            start_time: process_start_time(child.id())?,
        };
        register_cleanup(manager_record, 1, &record)?;
        write_active_session(Path::new(ACTIVE_SESSION_PATH), &record)?;
        if let Err(error) =
            outpost_login_manager::sleep::configure_session(&record, login.identity())
        {
            log_event("sleep-preferences-unavailable", &error.to_string());
        }
        log_event(
            "session-started",
            &format!(
                "pid={} uid={} session={}",
                child.id(),
                record.uid,
                session.id
            ),
        );
        let result = wait_for_session_and_broker(&mut child, &mut broker);
        remove_active_session(Path::new(ACTIVE_SESSION_PATH))?;
        terminate_child(&mut broker);
        if let Err(error) = login.close() {
            log_event(
                "session-cleanup-warning",
                &format!("class=pam error={error}"),
            );
        }
        let status = result?;
        log_event(
            "session-exited",
            &format!("status={}", status.code().unwrap_or(128)),
        );
        Ok(())
    }

    fn bind_socket(uid: u32, gid: u32) -> io::Result<UnixListener> {
        let path = Path::new(SOCKET_PATH);
        remove_socket()?;
        let listener = UnixListener::bind(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o660))?;
        // SAFETY: path is a live NUL-free CString and chown does not retain it.
        let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid socket path"))?;
        if unsafe { libc::chown(path.as_ptr(), uid, gid) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(listener)
    }

    fn remove_socket() -> io::Result<()> {
        match fs::remove_file(SOCKET_PATH) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn greeter_command(
        sessions: &[Session],
        default_session: &str,
        configuration: &LoginManagerConfiguration,
        presentation: &LoginPresentation,
    ) -> Session {
        let catalog = sessions
            .iter()
            .map(|session| format!("{}:{}", session.id, session.name.replace([':', ';'], " ")))
            .collect::<Vec<_>>()
            .join(";");
        let mut command: Vec<std::ffi::OsString> = vec![
            "/usr/bin/env".into(),
            "OUTPOST_GREETER_MODE=1".into(),
            format!("OUTPOST_LOGIN_SESSIONS={catalog}").into(),
            format!("OUTPOST_LOGIN_DEFAULT_SESSION={default_session}").into(),
        ];
        if let Some(banner) = &configuration.authentication.banner {
            command.push(format!("OUTPOST_LOGIN_BANNER={banner}").into());
        }
        if !configuration.authentication.power_actions {
            command.push("OUTPOST_LOGIN_POWER_ACTIONS_DISABLED=1".into());
        }
        if configuration.authentication.mode == AuthenticationMode::SmartCardOnly {
            command.push("OUTPOST_LOGIN_SMART_CARD_ONLY=1".into());
        }
        if let Some(background) = effective_login_background(configuration) {
            command.push(format!("OUTPOST_LOGIN_BACKGROUND={}", background.display()).into());
        }
        if configuration.background_locked {
            command.push("OUTPOST_LOGIN_BACKGROUND_LOCKED=1".into());
        }
        command.push(
            format!(
                "OUTPOST_LOGIN_CLOCK_FORMAT={}",
                presentation.clock_format.id()
            )
            .into(),
        );
        if presentation.reduced_motion {
            command.push("OUTPOST_LOGIN_REDUCED_MOTION=1".into());
        }
        if presentation.high_contrast {
            command.push("OUTPOST_LOGIN_HIGH_CONTRAST=1".into());
        }
        if configuration.presentation.clock_format_locked {
            command.push("OUTPOST_LOGIN_CLOCK_FORMAT_LOCKED=1".into());
        }
        if configuration.presentation.reduced_motion_locked {
            command.push("OUTPOST_LOGIN_REDUCED_MOTION_LOCKED=1".into());
        }
        if configuration.presentation.high_contrast_locked {
            command.push("OUTPOST_LOGIN_HIGH_CONTRAST_LOCKED=1".into());
        }
        command.push("/usr/bin/outpost-compositor".into());
        if headless_test() {
            command.extend(["--test-headless".into(), "1280x800".into()]);
        }
        Session {
            id: "outpost-greeter".to_owned(),
            name: "Outpost Greeter".to_owned(),
            command,
        }
    }

    fn needs_initial_login_background(
        configuration: &LoginManagerConfiguration,
        saved_available: bool,
    ) -> bool {
        !saved_available && configuration.background.is_none() && !configuration.background_locked
    }

    fn initialize_login_background(configuration: &LoginManagerConfiguration) -> io::Result<()> {
        if !needs_initial_login_background(configuration, trusted_user_background_available()) {
            return Ok(());
        }
        let id = match outpost_tokens::initial_background() {
            Some(id) => id,
            None => {
                let mut random = [0_u8; 1];
                File::open("/dev/urandom")?.read_exact(&mut random)?;
                let id = outpost_tokens::INITIAL_BACKGROUNDS[usize::from(random[0]) % 8];
                fs::create_dir_all(USER_LOGIN_BACKGROUND_DIRECTORY)?;
                let metadata = fs::symlink_metadata(USER_LOGIN_BACKGROUND_DIRECTORY)?;
                if !metadata.is_dir() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
                    return Err(io::Error::other(
                        "login background directory is not trusted",
                    ));
                }
                let pending = format!("{}.pending", outpost_tokens::INITIAL_BACKGROUND_PATH);
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o644)
                    .open(&pending)?;
                file.write_all(id.as_bytes())?;
                file.set_permissions(fs::Permissions::from_mode(0o644))?;
                file.sync_all()?;
                fs::rename(&pending, outpost_tokens::INITIAL_BACKGROUND_PATH)?;
                File::open(USER_LOGIN_BACKGROUND_DIRECTORY)?.sync_all()?;
                id.to_owned()
            }
        };
        let png = fs::read(format!("/usr/share/outpost/backgrounds/{id}.png"))?;
        install_user_login_background(&png)?;
        log_event("login-background-initialized", &format!("background={id}"));
        Ok(())
    }

    fn requested_overview_background(
        configuration: &LoginManagerConfiguration,
        presentation: Option<&LoginPresentation>,
    ) -> Option<&'static str> {
        if configuration.background_locked {
            return None;
        }
        let id = presentation?.background.as_deref()?;
        let id = if id == "default" { "aurora-fold" } else { id };
        outpost_tokens::background(id).map(|background| background.id)
    }

    fn effective_login_background(configuration: &LoginManagerConfiguration) -> Option<PathBuf> {
        if !configuration.background_locked && trusted_user_background_available() {
            return Some(PathBuf::from(USER_LOGIN_BACKGROUND_PATH));
        }
        configuration.background.clone()
    }

    fn trusted_user_background_available() -> bool {
        fs::symlink_metadata(USER_LOGIN_BACKGROUND_PATH).is_ok_and(|metadata| {
            metadata.is_file() && metadata.uid() == 0 && metadata.mode() & 0o022 == 0
        })
    }

    fn effective_login_presentation(
        configuration: &LoginManagerConfiguration,
        saved: &LoginPresentation,
    ) -> LoginPresentation {
        LoginPresentation {
            background: None,
            clock_format: if configuration.presentation.clock_format_locked {
                configuration.presentation.clock_format
            } else {
                saved.clock_format
            },
            reduced_motion: if configuration.presentation.reduced_motion_locked {
                configuration.presentation.reduced_motion
            } else {
                saved.reduced_motion
            },
            high_contrast: if configuration.presentation.high_contrast_locked {
                configuration.presentation.high_contrast
            } else {
                saved.high_contrast
            },
        }
    }

    fn load_user_login_presentation() -> LoginPresentation {
        let Ok(metadata) = fs::symlink_metadata(USER_LOGIN_PRESENTATION_PATH) else {
            return LoginPresentation::default();
        };
        if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
            return LoginPresentation::default();
        }
        let Ok(contents) = fs::read_to_string(USER_LOGIN_PRESENTATION_PATH) else {
            return LoginPresentation::default();
        };
        parse_user_login_presentation(&contents).unwrap_or_default()
    }

    fn parse_user_login_presentation(contents: &str) -> Option<LoginPresentation> {
        let mut presentation = LoginPresentation::default();
        for line in contents.lines() {
            let (key, value) = line.split_once('=')?;
            match key {
                "ClockFormat" => {
                    presentation.clock_format = match value {
                        "12-hour" => LoginClockFormat::TwelveHour,
                        "24-hour" => LoginClockFormat::TwentyFourHour,
                        _ => return None,
                    };
                }
                "ReducedMotion" => presentation.reduced_motion = parse_saved_bool(value)?,
                "HighContrast" => presentation.high_contrast = parse_saved_bool(value)?,
                _ => return None,
            }
        }
        Some(presentation)
    }

    fn parse_saved_bool(value: &str) -> Option<bool> {
        match value {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    fn persist_authenticated_login_presentation(
        requested: &LoginPresentation,
        saved: &LoginPresentation,
        configuration: &LoginManagerConfiguration,
    ) -> io::Result<()> {
        if !configuration.background_locked
            && let Some(background) = requested.background.as_deref()
        {
            let source = if background == "default" {
                PathBuf::from(DEFAULT_LOGIN_BACKGROUND_PATH)
            } else {
                outpost_tokens::background(background)
                    .map(|background| {
                        PathBuf::from(format!(
                            "/usr/share/outpost/backgrounds/{}.png",
                            background.id
                        ))
                    })
                    .ok_or_else(|| io::Error::other("unknown login background"))?
            };
            let png = fs::read(source)?;
            install_user_login_background(&png)?;
        }

        let effective = LoginPresentation {
            background: None,
            clock_format: if configuration.presentation.clock_format_locked {
                saved.clock_format
            } else {
                requested.clock_format
            },
            reduced_motion: if configuration.presentation.reduced_motion_locked {
                saved.reduced_motion
            } else {
                requested.reduced_motion
            },
            high_contrast: if configuration.presentation.high_contrast_locked {
                saved.high_contrast
            } else {
                requested.high_contrast
            },
        };
        fs::create_dir_all(USER_LOGIN_BACKGROUND_DIRECTORY)?;
        let pending = format!(
            "{USER_LOGIN_BACKGROUND_DIRECTORY}/.login-presentation-{}.pending",
            std::process::id()
        );
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&pending)?;
        let result = (|| {
            writeln!(file, "ClockFormat={}", effective.clock_format.id())?;
            writeln!(file, "ReducedMotion={}", effective.reduced_motion)?;
            writeln!(file, "HighContrast={}", effective.high_contrast)?;
            file.set_permissions(fs::Permissions::from_mode(0o644))?;
            file.sync_all()?;
            fs::rename(&pending, USER_LOGIN_PRESENTATION_PATH)?;
            File::open(USER_LOGIN_BACKGROUND_DIRECTORY)?.sync_all()
        })();
        if result.is_err() {
            let _ = fs::remove_file(&pending);
        }
        result
    }

    fn install_user_login_background(png: &[u8]) -> io::Result<(u32, u32)> {
        let dimensions = validate_login_background_png(png).map_err(io::Error::other)?;
        fs::create_dir_all(USER_LOGIN_BACKGROUND_DIRECTORY)?;
        let directory_metadata = fs::symlink_metadata(USER_LOGIN_BACKGROUND_DIRECTORY)?;
        if !directory_metadata.is_dir()
            || directory_metadata.uid() != 0
            || directory_metadata.mode() & 0o022 != 0
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "login background directory is not trusted",
            ));
        }
        let pending = format!(
            "{USER_LOGIN_BACKGROUND_DIRECTORY}/.login-background-{}.pending",
            std::process::id()
        );
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&pending)?;
        let result = (|| {
            file.write_all(png)?;
            file.set_permissions(fs::Permissions::from_mode(0o644))?;
            file.sync_all()?;
            fs::rename(&pending, USER_LOGIN_BACKGROUND_PATH)?;
            File::open(USER_LOGIN_BACKGROUND_DIRECTORY)?.sync_all()?;
            Ok(dimensions)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&pending);
        }
        result
    }

    fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
        use std::os::fd::AsRawFd;
        let mut credentials = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: credentials and length point to writable values of the sizes supplied.
        if unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut credentials).cast(),
                &raw mut length,
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(credentials.uid)
    }

    fn spawn_network_broker(uid: u32) -> io::Result<Child> {
        Command::new("/usr/sbin/outpost-network-broker")
            .env("OUTPOST_NETWORK_BROKER_UID", uid.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
    }

    fn terminate_child(child: &mut Child) {
        let _ = child.kill();
        let _ = child.wait();
    }

    fn wait_for_session_and_broker(
        session: &mut Child,
        broker: &mut Child,
    ) -> io::Result<std::process::ExitStatus> {
        loop {
            if let Some(status) = session.try_wait()? {
                cleanup_session_process_group(i32::try_from(session.id()).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "invalid session PID")
                })?)?;
                return Ok(status);
            }
            if let Some(status) = broker.try_wait()? {
                log_event(
                    "child-exited",
                    &format!("child=network-broker status={status}"),
                );
                let _ = terminate_session(session);
                return Err(io::Error::other("network broker exited during session"));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn configured_default_session(
        configuration: &LoginManagerConfiguration,
        sessions: &[Session],
    ) -> String {
        configuration
            .default_session
            .clone()
            .filter(|id| sessions.iter().any(|session| &session.id == id))
            .or_else(|| {
                sessions
                    .iter()
                    .find(|session| session.id == "outpost")
                    .map(|session| session.id.clone())
            })
            .unwrap_or_else(|| sessions[0].id.clone())
    }

    fn log_authentication_denial(error: AuthenticationError) {
        let class = match error {
            AuthenticationError::Denied => "denied",
            AuthenticationError::AccountUnavailable => "account",
            AuthenticationError::SessionUnavailable => "session",
            AuthenticationError::System => "system",
        };
        log_event("authentication-rejected", &format!("class={class}"));
    }

    fn system_action_name(action: SystemAction) -> &'static str {
        match action {
            SystemAction::Restart => "action=restart",
            SystemAction::PowerOff => "action=power-off",
        }
    }

    fn perform_system_action(action: SystemAction) -> io::Result<()> {
        let verb = match action {
            SystemAction::Restart => "reboot",
            SystemAction::PowerOff => "poweroff",
        };
        Command::new("/usr/bin/systemctl")
            .arg(verb)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()?;
        Ok(())
    }

    fn log_event(event: &str, fields: &str) {
        eprintln!("olm event={event} {fields}");
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn headless_requires_explicit_test_build_and_exact_argument() {
            assert_eq!(
                super::accepts_headless_flag(2),
                cfg!(feature = "test-headless")
            );
            assert!(!super::accepts_headless_flag(1));
            assert!(!super::accepts_headless_flag(3));
        }

        use super::*;
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};

        #[test]
        fn a_program_that_left_early_does_not_end_the_session() {
            let mut template = std::env::temp_dir()
                .join("outpost-unlock-XXXXXX")
                .into_os_string()
                .into_vec();
            template.push(0);
            // A new directory with an unused name that only this user can enter.
            // SAFETY: template is a writable string that ends with a zero byte.
            assert!(!unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null());
            template.pop();
            let directory = PathBuf::from(OsString::from_vec(template));
            let path = directory.join("socket");
            let socket = UnixListener::bind(&path).unwrap();
            socket.set_nonblocking(true).unwrap();
            let send = |request: &[u8]| {
                let mut form = UnixStream::connect(&path).unwrap();
                std::io::Write::write_all(&mut form, request).unwrap();
                form
            };
            // One request of each kind from a program that is gone before the
            // answer. The last three wait for their answers.
            for request in [
                b"v1 authenticate 7 5 7\nsomeonewrongoutpost".as_slice(),
                b"v1 system-action restart\n",
                b"v1 system-action power-off\n",
                b"v1 set-login-background 3\npng",
                b"v1 something else\n",
            ] {
                drop(send(request));
            }
            let waiting = [
                (b"v1 system-action restart\n".as_slice(), "v1 failed\n"),
                (b"v1 system-action power-off\n", "v1 failed\n"),
                (b"v1 authenticate 4 5 7\nelsewrongoutpost", "v1 denied\n"),
            ]
            .map(|(request, expected)| (send(request), expected));
            let uid = peer_uid(&waiting[0].0).unwrap();
            let configuration = LoginManagerConfiguration {
                background_locked: true,
                ..LoginManagerConfiguration::default()
            };
            let served = service_unlock_requests(&socket, "owner", "outpost", &configuration, uid);
            fs::remove_dir_all(&directory).unwrap();
            assert!(served.is_ok(), "{served:?}");
            for (mut program, expected) in waiting {
                let mut answer = String::new();
                program
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                std::io::Read::read_to_string(&mut program, &mut answer).unwrap();
                assert_eq!(answer, expected);
            }
        }

        #[test]
        fn selected_login_artwork_seeds_new_overview_unless_locked() {
            let mut configuration = LoginManagerConfiguration::default();
            let mut presentation = LoginPresentation {
                background: Some("moss-circuit".into()),
                ..LoginPresentation::default()
            };
            assert_eq!(
                requested_overview_background(&configuration, Some(&presentation)),
                Some("moss-circuit")
            );
            configuration.background_locked = true;
            assert_eq!(
                requested_overview_background(&configuration, Some(&presentation)),
                None
            );
            configuration.background_locked = false;
            presentation.background = Some("unknown".into());
            assert_eq!(
                requested_overview_background(&configuration, Some(&presentation)),
                None
            );
            assert_eq!(requested_overview_background(&configuration, None), None);
        }

        #[test]
        fn first_run_background_is_abstract_and_preserves_configuration() {
            let mut configuration = LoginManagerConfiguration::default();
            assert!(needs_initial_login_background(&configuration, false));
            assert!(!needs_initial_login_background(&configuration, true));
            configuration.background = Some(PathBuf::from("/custom.png"));
            assert!(!needs_initial_login_background(&configuration, false));
            configuration.background = None;
            configuration.background_locked = true;
            assert!(!needs_initial_login_background(&configuration, false));
            assert_eq!(outpost_tokens::INITIAL_BACKGROUNDS.len(), 8);
            for id in outpost_tokens::INITIAL_BACKGROUNDS {
                let background = outpost_tokens::background(id).unwrap();
                assert!(!background.default_eligible);
                assert_ne!(id, "summary-wallpaper");
            }
        }

        #[test]
        fn saved_login_presentation_is_exact_and_bounded() {
            let parsed = parse_user_login_presentation(
                "ClockFormat=12-hour\nReducedMotion=true\nHighContrast=false\n",
            )
            .unwrap();
            assert_eq!(parsed.clock_format, LoginClockFormat::TwelveHour);
            assert!(parsed.reduced_motion);
            assert!(!parsed.high_contrast);
            for contents in [
                "ClockFormat=local\nReducedMotion=true\nHighContrast=false\n",
                "ClockFormat=24-hour\nReducedMotion=yes\nHighContrast=false\n",
                "ClockFormat=24-hour\nReducedMotion=false\nSecurityPolicy=off\n",
            ] {
                assert_eq!(parse_user_login_presentation(contents), None);
            }
        }

        #[test]
        fn aurora_fold_is_the_factory_login_background() {
            assert_eq!(
                DEFAULT_LOGIN_BACKGROUND_PATH,
                "/usr/share/outpost/backgrounds/aurora-fold.png"
            );
        }

        #[test]
        fn administrator_locks_override_without_discarding_saved_choices() {
            let saved = LoginPresentation {
                background: None,
                clock_format: LoginClockFormat::TwelveHour,
                reduced_motion: true,
                high_contrast: false,
            };
            let mut configuration = LoginManagerConfiguration::default();
            configuration.presentation.clock_format_locked = true;
            configuration.presentation.clock_format = LoginClockFormat::TwentyFourHour;
            configuration.presentation.high_contrast_locked = true;
            configuration.presentation.high_contrast = true;
            let effective = effective_login_presentation(&configuration, &saved);
            assert_eq!(effective.clock_format, LoginClockFormat::TwentyFourHour);
            assert!(effective.reduced_motion);
            assert!(effective.high_contrast);
            assert_eq!(saved.clock_format, LoginClockFormat::TwelveHour);
            assert!(!saved.high_contrast);
        }
    }
}
