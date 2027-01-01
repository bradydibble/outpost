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
const PAM_CONV: c_int = 5;
const PAM_ESTABLISH_CRED: c_int = 0x0002;
const PAM_DELETE_CRED: c_int = 0x0004;
const PAM_CHANGE_AUTHTOK: c_int = 0x0020;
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
    fn pam_chauthtok(pamh: *mut PamHandle, flags: c_int) -> c_int;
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

/// Answers the questions of a password change. The bytes are a secret and are
/// zeroed when dropped.
pub type Prompter = Box<dyn FnMut(&str) -> io::Result<SecretBytes>>;

/// Receives PAM information and error text as PAM reports it.
pub type MessageSink = Box<dyn FnMut(bool, &str)>;

struct Conversation {
    username: CString,
    password: Vec<u8>,
    // Only the change of an expired password asks the person. A question before
    // that would tell a stranger that the account exists.
    changing_password: bool,
    prompter: Option<Prompter>,
    message_sink: Option<MessageSink>,
    // pam_authenticate's text is held until its status is known so an
    // unknown account is never confirmed by module text; later phases
    // report each message at once.
    hold_messages: bool,
    messages: Vec<(bool, String)>,
}

impl Drop for Conversation {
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
    prompter: Option<Prompter>,
    message_sink: Option<MessageSink>,
}

impl PamBackend {
    pub fn new(service: &str, tty: &str, desktop: &str) -> Result<Self, AuthenticationError> {
        Ok(Self {
            service: CString::new(service).map_err(|_| AuthenticationError::System)?,
            tty: CString::new(tty).map_err(|_| AuthenticationError::System)?,
            desktop: desktop.to_owned(),
            selinux: SelinuxTransition::default(),
            session_environment: BTreeMap::new(),
            prompter: None,
            message_sink: None,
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

    pub fn with_prompter(mut self, prompter: Prompter) -> Self {
        self.prompter = Some(prompter);
        self
    }

    pub fn with_message_sink(mut self, sink: MessageSink) -> Self {
        self.message_sink = Some(sink);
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
        let mut conversation = Conversation {
            username: CString::new(username).map_err(|_| AuthenticationError::Denied)?,
            password: CString::new(password.expose())
                .map_err(|_| AuthenticationError::Denied)?
                .into_bytes(),
            changing_password: false,
            prompter: self.prompter.take(),
            message_sink: self.message_sink.take(),
            hold_messages: true,
            messages: Vec::new(),
        };
        // PAM reaches the conversation through this pointer, so no reference to
        // it may live across a PAM call.
        let name = conversation.username.as_ptr();
        let conversation = &raw mut conversation;
        let pam_conversation = PamConversation {
            conv: Some(converse),
            appdata_ptr: conversation.cast(),
        };
        let mut handle = ptr::null_mut();
        // SAFETY: all pointers remain valid for the synchronous pam_start call.
        let status =
            unsafe { pam_start(self.service.as_ptr(), name, &pam_conversation, &mut handle) };
        if status != PAM_SUCCESS || handle.is_null() {
            return Err(map_status(status));
        }

        let result = self.finish_authentication(handle, username, conversation);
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
        conversation: *mut Conversation,
    ) -> Result<PamLogin, AuthenticationError> {
        // SAFETY: handle is a live libpam handle owned by this function.
        check(unsafe { pam_set_item(handle, PAM_TTY, self.tty.as_ptr().cast()) })?;
        // SAFETY: PAM calls are serialized on this owned handle.
        let status = unsafe { pam_authenticate(handle, 0) };
        // A message before the right password, such as the one about a locked
        // account, would tell a stranger that the account exists.
        check(status)?;
        {
            // SAFETY: the pointer is live, and no PAM call runs in this block.
            let conversation = unsafe { &mut *conversation };
            for (error, text) in mem::take(&mut conversation.messages) {
                if let Some(sink) = conversation.message_sink.as_mut() {
                    sink(error, &text);
                }
            }
            conversation.hold_messages = false;
        }
        // SAFETY: PAM calls are serialized on this owned handle.
        let status = unsafe { pam_acct_mgmt(handle, 0) };
        if status == PAM_NEW_AUTHTOK_REQD {
            // The modules ask for the current password again and then for the new
            // one. An application cannot hand them the first password: libpam
            // reserves the PAM_OLDAUTHTOK item for modules.
            // SAFETY: the pointer is live, and no PAM call runs now.
            unsafe { (*conversation).changing_password = true };
            // SAFETY: PAM calls are serialized on this owned handle.
            check(unsafe { pam_chauthtok(handle, PAM_CHANGE_AUTHTOK) })?;
        } else {
            check(status)?;
        }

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

        // The handle outlives the conversation of this login. Modules that speak
        // while the session opens or closes get a refusal in its place.
        let ended = PamConversation {
            conv: Some(converse),
            appdata_ptr: ptr::null_mut(),
        };
        // SAFETY: libpam copies the conversation before returning.
        check(unsafe { pam_set_item(handle, PAM_CONV, (&raw const ended).cast()) })?;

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

/// Pure per-message decision so conversation routing is testable without libpam.
fn respond(
    conversation: &mut Conversation,
    style: c_int,
    text: &str,
) -> Result<Option<SecretBytes>, ()> {
    match style {
        PAM_PROMPT_ECHO_OFF | PAM_PROMPT_ECHO_ON if conversation.changing_password => {
            let prompter = conversation.prompter.as_mut().ok_or(())?;
            prompter(text).map(Some).map_err(|_| ())
        }
        PAM_PROMPT_ECHO_OFF => SecretBytes::new(conversation.password.clone())
            .map(Some)
            .map_err(|_| ()),
        PAM_PROMPT_ECHO_ON => SecretBytes::new(conversation.username.as_bytes().to_vec())
            .map(Some)
            .map_err(|_| ()),
        PAM_ERROR_MSG | PAM_TEXT_INFO => {
            let error = style == PAM_ERROR_MSG;
            if conversation.hold_messages {
                conversation.messages.push((error, text.to_owned()));
            } else if let Some(sink) = conversation.message_sink.as_mut() {
                sink(error, text);
            }
            Ok(None)
        }
        _ => Err(()),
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
    // SAFETY: the callback appdata is the live Conversation value from authenticate.
    let conversation = unsafe { &mut *(appdata.cast::<Conversation>()) };

    for (index, message) in messages.iter().enumerate() {
        if message.is_null() {
            // SAFETY: response allocations created so far are owned here.
            unsafe { free_responses(responses, count) };
            return PAM_CONV_ERR;
        }
        // SAFETY: non-null message pointers are provided by libpam for this call.
        let style = unsafe { (**message).msg_style };
        // SAFETY: libpam supplies a NUL-terminated message string, if any.
        let text = if unsafe { (**message).msg }.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr((**message).msg) }
                .to_string_lossy()
                .into_owned()
        };
        match respond(conversation, style, &text) {
            Ok(Some(answer)) => {
                let bytes = answer.expose();
                // A prompter may return bytes with interior NULs; PAM cannot
                // carry those, so fail closed instead of truncating.
                if bytes.contains(&0) {
                    // SAFETY: response allocations created so far are owned here.
                    unsafe { free_responses(responses, count) };
                    return PAM_CONV_ERR;
                }
                // SAFETY: calloc returns len+1 zeroed bytes, checked for null
                // below; the copy fills them and the last byte stays the NUL
                // that libpam frees.
                let duplicate = unsafe { libc::calloc(bytes.len() + 1, 1) }.cast::<c_char>();
                if duplicate.is_null() {
                    // SAFETY: response allocations created so far are owned here.
                    unsafe { free_responses(responses, count) };
                    return PAM_CONV_ERR;
                }
                // SAFETY: duplicate has bytes.len()+1 writable bytes.
                unsafe {
                    ptr::copy_nonoverlapping(bytes.as_ptr(), duplicate.cast::<u8>(), bytes.len());
                }
                // SAFETY: responses has `count` initialized elements.
                unsafe { (*responses.add(index)).resp = duplicate };
            }
            Ok(None) => {}
            Err(()) => {
                // SAFETY: response allocations created so far are owned here.
                unsafe { free_responses(responses, count) };
                return PAM_CONV_ERR;
            }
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
            // SAFETY: each response was allocated by calloc above.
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

#[cfg(test)]
mod conversation_tests {
    use super::*;
    use std::{cell::RefCell, collections::VecDeque, rc::Rc};

    /// Questions observed by a test.
    type AskedLog = Rc<RefCell<Vec<String>>>;
    /// Messages observed by a test: (error flag, text).
    type ReportedLog = Rc<RefCell<Vec<(bool, String)>>>;

    fn conversation_with(answers: Vec<Vec<u8>>) -> (Conversation, AskedLog, ReportedLog) {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let reported = Rc::new(RefCell::new(Vec::new()));
        let mut remaining = VecDeque::from(answers);
        let prompter: Prompter = {
            let asked = Rc::clone(&asked);
            Box::new(move |question| {
                asked.borrow_mut().push(question.to_owned());
                let answer = remaining
                    .pop_front()
                    .ok_or_else(|| io::Error::other("no answer"))?;
                SecretBytes::new(answer).map_err(|_| io::Error::other("test answer too long"))
            })
        };
        let sink: MessageSink = {
            let reported = Rc::clone(&reported);
            Box::new(move |error, text| {
                reported.borrow_mut().push((error, text.to_owned()));
            })
        };
        (
            Conversation {
                username: CString::new("alice").unwrap(),
                password: b"secret".to_vec(),
                changing_password: false,
                prompter: Some(prompter),
                message_sink: Some(sink),
                hold_messages: false,
                messages: Vec::new(),
            },
            asked,
            reported,
        )
    }

    fn answer(conversation: &mut Conversation, style: c_int, question: &str) -> Vec<u8> {
        respond(conversation, style, question)
            .unwrap()
            .unwrap()
            .expose()
            .to_vec()
    }

    #[test]
    fn only_a_password_change_asks_the_person() {
        let (mut conversation, asked, _) =
            conversation_with(vec![b"secret".to_vec(), b"renewed".to_vec()]);
        for question in ["Password:", "PIN:"] {
            assert_eq!(
                answer(&mut conversation, PAM_PROMPT_ECHO_OFF, question),
                b"secret"
            );
        }
        assert_eq!(
            answer(&mut conversation, PAM_PROMPT_ECHO_ON, "login:"),
            b"alice"
        );
        assert!(asked.borrow().is_empty());

        conversation.changing_password = true;
        assert_eq!(
            answer(&mut conversation, PAM_PROMPT_ECHO_OFF, "Current password:"),
            b"secret"
        );
        assert_eq!(
            answer(&mut conversation, PAM_PROMPT_ECHO_OFF, "New password:"),
            b"renewed"
        );
        assert_eq!(*asked.borrow(), ["Current password:", "New password:"]);
    }

    #[test]
    fn message_styles_reach_the_sink_or_the_held_buffer() {
        let (mut conversation, _, reported) = conversation_with(Vec::new());
        assert!(
            respond(&mut conversation, PAM_ERROR_MSG, "locked out")
                .unwrap()
                .is_none()
        );
        assert!(
            respond(&mut conversation, PAM_TEXT_INFO, "welcome")
                .unwrap()
                .is_none()
        );
        assert_eq!(
            *reported.borrow(),
            vec![
                (true, "locked out".to_owned()),
                (false, "welcome".to_owned())
            ]
        );
        conversation.hold_messages = true;
        assert!(
            respond(&mut conversation, PAM_ERROR_MSG, "held back")
                .unwrap()
                .is_none()
        );
        assert_eq!(conversation.messages, vec![(true, "held back".to_owned())]);
    }

    #[test]
    fn prompter_errors_and_unknown_styles_fail_closed() {
        let (mut conversation, _, _) = conversation_with(Vec::new());
        conversation.changing_password = true;
        assert!(respond(&mut conversation, PAM_PROMPT_ECHO_OFF, "New password:").is_err());
        assert!(respond(&mut conversation, 99, "odd").is_err());
        conversation.prompter = None;
        assert!(respond(&mut conversation, PAM_PROMPT_ECHO_OFF, "New password:").is_err());
    }

    #[test]
    fn an_ended_conversation_refuses_every_message() {
        let message = PamMessage {
            msg_style: PAM_TEXT_INFO,
            msg: c"Last login".as_ptr(),
        };
        let mut messages = [&raw const message];
        let mut responses = ptr::null_mut();
        // SAFETY: the message outlives the call and a null conversation is allowed.
        let status = unsafe { converse(1, messages.as_mut_ptr(), &mut responses, ptr::null_mut()) };
        assert_eq!(status, PAM_CONV_ERR);
        assert!(responses.is_null());
    }
}
