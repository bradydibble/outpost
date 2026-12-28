//! Minimal libpam adapter. OLM owns the PAM handle until the graphical child
//! exits so `pam_close_session` always runs in the privileged parent.

use std::{
    collections::BTreeMap,
    ffi::{CStr, CString, c_char, c_int, c_void},
    io, mem, ptr,
};

use crate::{
    AuthenticatedIdentity, AuthenticationBackend, AuthenticationError, ManagedLogin, SecretBytes,
    SelinuxTransition,
};

const PAM_SUCCESS: c_int = 0;
const PAM_OPEN_ERR: c_int = 1;
const PAM_AUTH_ERR: c_int = 7;
const PAM_CRED_INSUFFICIENT: c_int = 8;
const PAM_AUTHINFO_UNAVAIL: c_int = 9;
const PAM_USER_UNKNOWN: c_int = 10;
const PAM_MAXTRIES: c_int = 11;
const PAM_NEW_AUTHTOK_REQD: c_int = 12;
const PAM_ACCT_EXPIRED: c_int = 13;
const PAM_SESSION_ERR: c_int = 14;
const PAM_CRED_UNAVAIL: c_int = 15;
const PAM_CRED_EXPIRED: c_int = 16;
const PAM_CRED_ERR: c_int = 17;
const PAM_CONV_ERR: c_int = 19;

const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;

const PAM_TTY: c_int = 3;
const PAM_ESTABLISH_CRED: c_int = 0x0002;
const PAM_DELETE_CRED: c_int = 0x0004;
const PAM_SILENT: c_int = 0x8000;

#[repr(C)]
struct PamHandle {
    _private: [u8; 0],
}

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

#[repr(C)]
struct PamConversation {
    conv: Option<
        unsafe extern "C" fn(
            c_int,
            *mut *const PamMessage,
            *mut *mut PamResponse,
            *mut c_void,
        ) -> c_int,
    >,
    appdata_ptr: *mut c_void,
}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(
        service_name: *const c_char,
        user: *const c_char,
        pam_conversation: *const PamConversation,
        pamh: *mut *mut PamHandle,
    ) -> c_int;
    fn pam_end(pamh: *mut PamHandle, pam_status: c_int) -> c_int;
    fn pam_authenticate(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_acct_mgmt(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_setcred(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_open_session(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_close_session(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_set_item(pamh: *mut PamHandle, item_type: c_int, item: *const c_void) -> c_int;
    fn pam_putenv(pamh: *mut PamHandle, name_value: *const c_char) -> c_int;
    fn pam_getenvlist(pamh: *mut PamHandle) -> *mut *mut c_char;
}

#[link(name = "selinux")]
unsafe extern "C" {
    fn is_selinux_enabled() -> c_int;
    fn freecon(context: *mut c_char);
    fn getexeccon(context: *mut *mut c_char) -> c_int;
    fn setexeccon(context: *const c_char) -> c_int;
}

// With SELinux disabled, /proc/self/attr/exec may return EINVAL. Only
// skip context handling on a definitive disabled result, never on error.
fn context_enabled(status: c_int) -> io::Result<bool> {
    match status {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(io::Error::last_os_error()),
    }
}

#[test]
fn context_requires_positive_detection_of_disabled_selinux() {
    assert!(!context_enabled(0).unwrap());
    assert!(context_enabled(1).unwrap());
    assert!(context_enabled(-1).is_err());
}

/// Administrator-selected execution context installed by `pam_selinux`.
pub struct ExecContext(CString);

/// Capture the pending context without interpreting or logging it.
pub fn capture_exec_context() -> io::Result<Option<ExecContext>> {
    // SAFETY: libselinux takes no arguments and returns the kernel status.
    if !context_enabled(unsafe { is_selinux_enabled() })? {
        return Ok(None);
    }
    let mut context = ptr::null_mut();
    // SAFETY: libselinux initializes `context` and transfers ownership of any
    // returned allocation to the caller.
    if unsafe { getexeccon(&mut context) } < 0 {
        return Err(io::Error::last_os_error());
    }
    if context.is_null() {
        return Ok(None);
    }
    // SAFETY: a successful non-null result is a libselinux-owned C string.
    let value = unsafe { CStr::from_ptr(context) }.to_owned();
    // SAFETY: `context` is the allocation returned by `getexeccon` above.
    unsafe { freecon(context) };
    Ok(Some(ExecContext(value)))
}

/// Restore the captured administrator-selected context for the next exec.
pub fn restore_exec_context(context: &ExecContext) -> io::Result<()> {
    // SAFETY: libselinux reads but does not retain the valid C string.
    if unsafe { setexeccon(context.0.as_ptr()) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Clear the one-shot execution context installed by `pam_selinux`.
pub fn clear_exec_context() -> io::Result<()> {
    // SAFETY: libselinux takes no arguments and returns the kernel status.
    if !context_enabled(unsafe { is_selinux_enabled() })? {
        return Ok(());
    }
    // SAFETY: libselinux defines a null context as clearing the pending exec
    // context for the calling process and does not retain the pointer.
    if unsafe { setexeccon(ptr::null()) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

struct Credentials {
    username: CString,
    password: Vec<u8>,
}

impl Drop for Credentials {
    fn drop(&mut self) {
        self.password.fill(0);
        std::hint::black_box(&self.password);
    }
}

pub struct PamBackend {
    service: CString,
    tty: CString,
    desktop: String,
    selinux: SelinuxTransition,
    session_environment: BTreeMap<String, String>,
}

impl PamBackend {
    pub fn new(service: &str, tty: &str, desktop: &str) -> Result<Self, AuthenticationError> {
        Ok(Self {
            service: CString::new(service).map_err(|_| AuthenticationError::System)?,
            tty: CString::new(tty).map_err(|_| AuthenticationError::System)?,
            desktop: desktop.to_owned(),
            selinux: SelinuxTransition::default(),
            session_environment: BTreeMap::new(),
        })
    }

    pub fn with_selinux_transition(mut self, transition: SelinuxTransition) -> Self {
        self.selinux = transition;
        self
    }

    pub fn with_session_environment(
        mut self,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        self.session_environment.insert(name.into(), value.into());
        self
    }
}

pub struct PamLogin {
    handle: *mut PamHandle,
    identity: AuthenticatedIdentity,
    session_open: bool,
    credentials_established: bool,
}

impl AuthenticationBackend for PamBackend {
    type Login = PamLogin;

    fn authenticate(
        &mut self,
        username: &str,
        password: &SecretBytes,
    ) -> Result<Self::Login, AuthenticationError> {
        let mut credentials = Credentials {
            username: CString::new(username).map_err(|_| AuthenticationError::Denied)?,
            password: CString::new(password.expose())
                .map_err(|_| AuthenticationError::Denied)?
                .into_bytes_with_nul(),
        };
        let conversation = PamConversation {
            conv: Some(converse),
            appdata_ptr: (&mut credentials as *mut Credentials).cast(),
        };
        let mut handle = ptr::null_mut();
        // SAFETY: all pointers remain valid for the synchronous pam_start call.
        let status = unsafe {
            pam_start(
                self.service.as_ptr(),
                credentials.username.as_ptr(),
                &conversation,
                &mut handle,
            )
        };
        if status != PAM_SUCCESS || handle.is_null() {
            return Err(map_status(status));
        }

        let result = self.finish_authentication(handle, username);
        if result.is_err() {
            // SAFETY: pam_start returned this live handle and no owner escaped.
            unsafe { pam_end(handle, status) };
        }
        result
    }
}

impl PamBackend {
    fn finish_authentication(
        &self,
        handle: *mut PamHandle,
        username: &str,
    ) -> Result<PamLogin, AuthenticationError> {
        // SAFETY: handle is a live libpam handle owned by this function.
        check(unsafe { pam_set_item(handle, PAM_TTY, self.tty.as_ptr().cast()) })?;
        // SAFETY: PAM calls are serialized on this owned handle.
        check(unsafe { pam_authenticate(handle, PAM_SILENT) })?;
        // SAFETY: PAM calls are serialized on this owned handle.
        check(unsafe { pam_acct_mgmt(handle, PAM_SILENT) })?;

        let mut environment = vec![
            "XDG_SESSION_TYPE=wayland".to_owned(),
            "XDG_SESSION_CLASS=user".to_owned(),
            format!("XDG_SESSION_DESKTOP={}", self.desktop),
        ];
        environment.extend(self.selinux.environment());
        environment.extend(
            self.session_environment
                .iter()
                .map(|(name, value)| format!("{name}={value}")),
        );
        for value in environment {
            let value = CString::new(value).map_err(|_| AuthenticationError::System)?;
            // SAFETY: libpam copies the environment assignment before returning.
            check(unsafe { pam_putenv(handle, value.as_ptr()) })?;
        }

        let identity = lookup_identity(username)?;

        Ok(PamLogin {
            handle,
            identity,
            session_open: false,
            credentials_established: false,
        })
    }
}

impl ManagedLogin for PamLogin {
    fn identity(&self) -> &AuthenticatedIdentity {
        &self.identity
    }

    fn open(&mut self) -> Result<(), AuthenticationError> {
        if self.session_open {
            return Ok(());
        }
        // SAFETY: PAM calls are serialized on this exclusively owned handle.
        check(unsafe { pam_setcred(self.handle, PAM_ESTABLISH_CRED) })?;
        self.credentials_established = true;
        // SAFETY: PAM calls are serialized on this exclusively owned handle.
        if let Err(error) = check(unsafe { pam_open_session(self.handle, PAM_SILENT) }) {
            // SAFETY: credentials were established on this handle above.
            unsafe { pam_setcred(self.handle, PAM_DELETE_CRED | PAM_SILENT) };
            self.credentials_established = false;
            return Err(error);
        }
        self.session_open = true;
        self.identity.environment = pam_environment(self.handle);
        Ok(())
    }

    fn close(&mut self) -> Result<(), AuthenticationError> {
        self.close_inner()
    }
}

impl PamLogin {
    fn close_inner(&mut self) -> Result<(), AuthenticationError> {
        let mut first_error = None;
        if self.session_open {
            // SAFETY: this object exclusively owns the live PAM handle.
            let status = unsafe { pam_close_session(self.handle, PAM_SILENT) };
            self.session_open = false;
            if status != PAM_SUCCESS {
                first_error = Some(map_status(status));
            }
        }
        if self.credentials_established {
            // SAFETY: this object exclusively owns the live PAM handle.
            let status = unsafe { pam_setcred(self.handle, PAM_DELETE_CRED | PAM_SILENT) };
            self.credentials_established = false;
            if status != PAM_SUCCESS && first_error.is_none() {
                first_error = Some(map_status(status));
            }
        }
        if !self.handle.is_null() {
            // SAFETY: this is the final operation on the exclusively owned handle.
            let status = unsafe { pam_end(self.handle, PAM_SUCCESS) };
            self.handle = ptr::null_mut();
            if status != PAM_SUCCESS && first_error.is_none() {
                first_error = Some(map_status(status));
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

impl Drop for PamLogin {
    fn drop(&mut self) {
        let _ = self.close_inner();
    }
}

unsafe extern "C" fn converse(
    message_count: c_int,
    messages: *mut *const PamMessage,
    responses_out: *mut *mut PamResponse,
    appdata: *mut c_void,
) -> c_int {
    if message_count <= 0 || messages.is_null() || responses_out.is_null() || appdata.is_null() {
        return PAM_CONV_ERR;
    }
    let count = message_count as usize;
    // SAFETY: libpam supplies `message_count` message pointers for this callback.
    let messages = unsafe { std::slice::from_raw_parts(messages, count) };
    // SAFETY: calloc returns suitably aligned storage, checked for null below.
    let responses =
        unsafe { libc::calloc(count, mem::size_of::<PamResponse>()) }.cast::<PamResponse>();
    if responses.is_null() {
        return PAM_CONV_ERR;
    }
    // SAFETY: the callback appdata is the live Credentials value from authenticate.
    let credentials = unsafe { &*(appdata.cast::<Credentials>()) };

    for (index, message) in messages.iter().enumerate() {
        if message.is_null() {
            // SAFETY: response allocations created so far are owned here.
            unsafe { free_responses(responses, count) };
            return PAM_CONV_ERR;
        }
        // SAFETY: non-null message pointers are provided by libpam for this call.
        let style = unsafe { (**message).msg_style };
        let answer = match style {
            PAM_PROMPT_ECHO_OFF => Some(credentials.password.as_ptr().cast()),
            PAM_PROMPT_ECHO_ON => Some(credentials.username.as_ptr()),
            PAM_ERROR_MSG | PAM_TEXT_INFO => None,
            _ => {
                // SAFETY: response allocations created so far are owned here.
                unsafe { free_responses(responses, count) };
                return PAM_CONV_ERR;
            }
        };
        if let Some(answer) = answer {
            // SAFETY: answer is a valid NUL-terminated CString.
            let duplicate = unsafe { libc::strdup(answer) };
            if duplicate.is_null() {
                // SAFETY: response allocations created so far are owned here.
                unsafe { free_responses(responses, count) };
                return PAM_CONV_ERR;
            }
            // SAFETY: responses has `count` initialized elements.
            unsafe { (*responses.add(index)).resp = duplicate };
        }
    }
    // SAFETY: libpam owns and frees the returned response array after the callback.
    unsafe { *responses_out = responses };
    PAM_SUCCESS
}

unsafe fn free_responses(responses: *mut PamResponse, count: usize) {
    for index in 0..count {
        // SAFETY: caller guarantees `responses` has `count` elements.
        let response = unsafe { (*responses.add(index)).resp };
        if !response.is_null() {
            // SAFETY: each response was allocated by strdup.
            unsafe { libc::free(response.cast()) };
        }
    }
    // SAFETY: responses was allocated by calloc.
    unsafe { libc::free(responses.cast()) };
}

fn check(status: c_int) -> Result<(), AuthenticationError> {
    if status == PAM_SUCCESS {
        Ok(())
    } else {
        Err(map_status(status))
    }
}

fn map_status(status: c_int) -> AuthenticationError {
    match status {
        PAM_AUTH_ERR | PAM_CRED_INSUFFICIENT | PAM_USER_UNKNOWN | PAM_MAXTRIES => {
            AuthenticationError::Denied
        }
        PAM_NEW_AUTHTOK_REQD | PAM_ACCT_EXPIRED | PAM_CRED_EXPIRED => {
            AuthenticationError::AccountUnavailable
        }
        PAM_OPEN_ERR | PAM_AUTHINFO_UNAVAIL | PAM_SESSION_ERR | PAM_CRED_UNAVAIL | PAM_CRED_ERR
        | PAM_CONV_ERR => AuthenticationError::SessionUnavailable,
        _ => AuthenticationError::System,
    }
}

fn lookup_identity(username: &str) -> Result<AuthenticatedIdentity, AuthenticationError> {
    let username = CString::new(username).map_err(|_| AuthenticationError::Denied)?;
    // 16 KiB is above the portable minimum and avoids unbounded allocation.
    let mut buffer = vec![0_u8; 16 * 1024];
    // SAFETY: zero is a valid initial state for passwd filled by getpwnam_r.
    let mut passwd = unsafe { mem::zeroed::<libc::passwd>() };
    let mut result = ptr::null_mut();
    // SAFETY: all output storage is live and sized for this synchronous call.
    let status = unsafe {
        libc::getpwnam_r(
            username.as_ptr(),
            &mut passwd,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            &mut result,
        )
    };
    if status != 0 || result.is_null() {
        return Err(AuthenticationError::Denied);
    }
    Ok(AuthenticatedIdentity {
        username: username.to_string_lossy().into_owned(),
        uid: passwd.pw_uid,
        gid: passwd.pw_gid,
        // SAFETY: successful getpwnam_r points these fields into `buffer`.
        home: unsafe { CStr::from_ptr(passwd.pw_dir) }
            .to_string_lossy()
            .into_owned(),
        // SAFETY: successful getpwnam_r points these fields into `buffer`.
        shell: unsafe { CStr::from_ptr(passwd.pw_shell) }
            .to_string_lossy()
            .into_owned(),
        environment: BTreeMap::new(),
    })
}

fn pam_environment(handle: *mut PamHandle) -> BTreeMap<String, String> {
    let mut environment = BTreeMap::new();
    // SAFETY: handle is live and pam_getenvlist returns a null-terminated array.
    let values = unsafe { pam_getenvlist(handle) };
    if values.is_null() {
        return environment;
    }
    let mut index = 0;
    loop {
        // SAFETY: the array is terminated by a null pointer.
        let value = unsafe { *values.add(index) };
        if value.is_null() {
            break;
        }
        // SAFETY: each non-null entry is a NUL-terminated allocation from libpam.
        let value_string = unsafe { CStr::from_ptr(value) }.to_string_lossy();
        if let Some((name, value)) = value_string.split_once('=') {
            environment.insert(name.to_owned(), value.to_owned());
        }
        // SAFETY: pam_getenvlist documents caller ownership via free.
        unsafe { libc::free(value.cast()) };
        index += 1;
    }
    // SAFETY: pam_getenvlist documents caller ownership via free.
    unsafe { libc::free(values.cast()) };
    environment
}
