//! Starting a program that can't reach your files or the internet, for
//! reading PDFs (see [`crate::apart`]).
//!
//! - Windows: it runs in an AppContainer without any capabilities, in a job
//!   that lets it start no other program.
//! - macOS: it locks itself with the system's sandbox once PDFium is loaded.
//! - Linux (only used for development): it isn't locked.

pub use system::*;

/// What a PDF reader may still do on a Mac: see the system's own files and
/// the fonts, and nothing else.
#[cfg(target_os = "macos")]
mod profile {
    pub fn text(home: &str) -> String {
        // (A quoted string in the sandbox's own language.)
        let home = home.replace('\\', "\\\\").replace('"', "\\\"");
        format!(
            r#"(version 1)
(deny default)
(allow sysctl-read)
(allow file-read-metadata (literal "/"))
(allow file-read*
    (subpath "/System/Library")
    (subpath "/Library/Fonts")
    (subpath "/usr/lib")
    (subpath "/usr/share")
    (subpath "{home}/Library/Fonts")
    (literal "/dev/random")
    (literal "/dev/urandom"))
(allow mach-lookup
    (global-name "com.apple.fonts")
    (global-name "com.apple.FontObjectsServer"))
"#
        )
    }
}

#[cfg(not(windows))]
mod system {
    use std::io::Write;
    use std::path::Path;
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

    use anyhow::{Context, Result};

    pub struct Program {
        child: Child,
        input: ChildStdin,
    }

    impl Program {
        pub fn input(&mut self) -> &mut impl Write {
            &mut self.input
        }

        /// Whether it was locked from outside. (Here it does that itself.)
        pub fn locked(&self) -> bool {
            false
        }

        pub fn stop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    pub fn start(path: &Path, arg: &str) -> Result<(Program, ChildStdout)> {
        let mut child = Command::new(path)
            .arg(arg)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take().context("no way in")?;
        let output = child.stdout.take().context("no way out")?;
        Ok((Program { child, input }, output))
    }

    /// Gives up this program's rights for good. Returns whether that worked.
    #[cfg(target_os = "macos")]
    pub fn lock() -> bool {
        use std::ffi::{CString, c_char, c_int};
        unsafe extern "C" {
            fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| "/var/empty".into());
        let Ok(text) = CString::new(super::profile::text(&home)) else {
            return false;
        };
        let mut error = std::ptr::null_mut();
        // SAFETY: both point to valid memory for the call; the error text, if
        // any, is left to leak.
        unsafe { sandbox_init(text.as_ptr(), 0, &mut error) == 0 }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn lock() -> bool {
        false
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::{OsStr, c_void};
    use std::fs::File;
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use anyhow::{Result, ensure};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Security::Authorization::*;
    use windows_sys::Win32::Security::Isolation::*;
    use windows_sys::Win32::Security::*;
    use windows_sys::Win32::Storage::FileSystem::{FILE_GENERIC_EXECUTE, FILE_GENERIC_READ};
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Pipes::CreatePipe;
    use windows_sys::Win32::System::Threading::*;

    /// The container's name on this computer.
    const NAME: &str = "MarkitPDF.Reader";

    pub struct Program {
        process: OwnedHandle,
        /// Closing it ends the program.
        _job: Option<OwnedHandle>,
        input: File,
        locked: bool,
    }

    impl Program {
        pub fn input(&mut self) -> &mut impl Write {
            &mut self.input
        }

        pub fn locked(&self) -> bool {
            self.locked
        }

        pub fn stop(&mut self) {
            // SAFETY: the handle is open for as long as `self` is.
            unsafe { TerminateProcess(self.process.as_raw_handle(), 1) };
        }
    }

    /// (Windows locks it from outside, as it starts.)
    pub fn lock() -> bool {
        false
    }

    pub fn start(path: &Path, arg: &str) -> Result<(Program, File)> {
        // Without the container (an old or unusual Windows), PDFs still open;
        // the app then says that it isn't locked.
        container()
            .and_then(|sid| {
                allow(path, sid.0);
                if let Some(dir) = path.parent() {
                    allow(&dir.join("pdfium.dll"), sid.0);
                    allow(&dir.join("pdfium").join("bin").join("pdfium.dll"), sid.0);
                }
                if let Ok(dir) = std::env::var("MARKITPDF_PDFIUM_DIR") {
                    allow(&Path::new(&dir).join("pdfium.dll"), sid.0);
                }
                spawn(path, arg, Some(sid.0))
            })
            .or_else(|_| spawn(path, arg, None))
    }

    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain([0]).collect()
    }

    struct Sid(PSID);

    impl Drop for Sid {
        fn drop(&mut self) {
            // SAFETY: it came from one of the two calls in `container`.
            unsafe { FreeSid(self.0) };
        }
    }

    /// The container's identity; the container is made on first use.
    fn container() -> Result<Sid> {
        let name = wide(OsStr::new(NAME));
        let text = wide(OsStr::new("MarkitPDF PDF reader"));
        let mut sid: PSID = null_mut();
        // SAFETY: the strings end in a zero and `sid` is written to.
        unsafe {
            let made = CreateAppContainerProfile(
                name.as_ptr(),
                text.as_ptr(),
                text.as_ptr(),
                null(),
                0,
                &mut sid,
            );
            if made < 0 {
                // It is there already.
                let found = DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid);
                ensure!(found >= 0, "no container ({made:#x}, {found:#x})");
            }
        }
        Ok(Sid(sid))
    }

    /// Lets the container read one file: the app and PDFium are often in a
    /// folder of yours. In Program Files this isn't allowed, nor needed.
    fn allow(file: &Path, sid: PSID) {
        if !file.is_file() {
            return;
        }
        let name = wide(file.as_os_str());
        // SAFETY: every pointer is valid for its call, and what Windows
        // allocates is freed once.
        unsafe {
            let (mut old, mut descriptor) = (null_mut(), null_mut());
            if GetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut old,
                null_mut(),
                &mut descriptor,
            ) != ERROR_SUCCESS
            {
                return;
            }
            let entry = EXPLICIT_ACCESS_W {
                grfAccessPermissions: FILE_GENERIC_READ | FILE_GENERIC_EXECUTE,
                grfAccessMode: GRANT_ACCESS,
                grfInheritance: NO_INHERITANCE,
                Trustee: TRUSTEE_W {
                    pMultipleTrustee: null_mut(),
                    MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                    TrusteeForm: TRUSTEE_IS_SID,
                    TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                    ptstrName: sid.cast(),
                },
            };
            let mut new = null_mut();
            if SetEntriesInAclW(1, &entry, old, &mut new) == ERROR_SUCCESS {
                SetNamedSecurityInfoW(
                    name.as_ptr(),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION,
                    null_mut(),
                    null_mut(),
                    new,
                    null(),
                );
                LocalFree(new.cast());
            }
            LocalFree(descriptor);
        }
    }

    /// A pipe: the end to read from and the end to write to.
    fn pipe() -> Result<(File, File)> {
        let (mut read, mut write) = (null_mut(), null_mut());
        // SAFETY: both are written to, and owned from then on.
        unsafe {
            ensure!(
                CreatePipe(&mut read, &mut write, null(), 1 << 20) != 0,
                "no pipe"
            );
            Ok((File::from_raw_handle(read), File::from_raw_handle(write)))
        }
    }

    /// Starts the program, in the container `sid` if there is one.
    fn spawn(path: &Path, arg: &str, sid: Option<PSID>) -> Result<(Program, File)> {
        let (their_input, input) = pipe()?;
        let (output, their_output) = pipe()?;
        let theirs = [their_input.as_raw_handle(), their_output.as_raw_handle()];
        let exe = wide(path.as_os_str());
        let mut line = wide(OsStr::new(&format!("\"{}\" {arg}", path.display())));
        let rights = SECURITY_CAPABILITIES {
            AppContainerSid: sid.unwrap_or(null_mut()),
            Capabilities: null_mut(),
            CapabilityCount: 0,
            Reserved: 0,
        };
        // SAFETY: the list, `rights`, `theirs` and the strings outlive the
        // call that uses them; the handles are owned right after it.
        unsafe {
            for h in theirs {
                ensure!(
                    SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) != 0,
                    "the pipe can't be passed on"
                );
            }
            let mut size = 0;
            InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut size);
            let mut room = vec![0usize; size.div_ceil(size_of::<usize>())];
            let list: LPPROC_THREAD_ATTRIBUTE_LIST = room.as_mut_ptr().cast();
            ensure!(
                InitializeProcThreadAttributeList(list, 2, 0, &mut size) != 0,
                "no list"
            );
            // Only the two pipes are passed on, not whatever else is open.
            let mut fine = UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                theirs.as_ptr().cast::<c_void>(),
                size_of_val(&theirs),
                null_mut(),
                null(),
            ) != 0;
            if sid.is_some() {
                fine &= UpdateProcThreadAttribute(
                    list,
                    0,
                    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
                    (&raw const rights).cast(),
                    size_of_val(&rights),
                    null_mut(),
                    null(),
                ) != 0;
            }
            let mut about: STARTUPINFOEXW = std::mem::zeroed();
            about.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            about.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            about.StartupInfo.hStdInput = theirs[0];
            about.StartupInfo.hStdOutput = theirs[1];
            about.lpAttributeList = list;
            let mut made: PROCESS_INFORMATION = std::mem::zeroed();
            let started = fine
                && CreateProcessW(
                    exe.as_ptr(),
                    line.as_mut_ptr(),
                    null(),
                    null(),
                    1,
                    EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW | CREATE_SUSPENDED,
                    null(),
                    null(),
                    &about.StartupInfo,
                    &mut made,
                ) != 0;
            DeleteProcThreadAttributeList(list);
            ensure!(started, "{}", std::io::Error::last_os_error());
            let process = OwnedHandle::from_raw_handle(made.hProcess);
            let thread = OwnedHandle::from_raw_handle(made.hThread);
            let job = alone(&process);
            ResumeThread(thread.as_raw_handle());
            let locked = sid.is_some() && job.is_some();
            let program = Program {
                process,
                _job: job,
                input,
                locked,
            };
            Ok((program, output))
        }
    }

    /// Puts the program in a job: it can start no other, and ends with the app.
    fn alone(process: &OwnedHandle) -> Option<OwnedHandle> {
        // SAFETY: the job's handle is owned at once, and `limits` is what the
        // call for this kind of information takes.
        unsafe {
            let job = CreateJobObjectW(null(), null());
            if job.is_null() {
                return None;
            }
            let job = OwnedHandle::from_raw_handle(job);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            limits.BasicLimitInformation.ActiveProcessLimit = 1;
            let fine = SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            ) != 0
                && AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle()) != 0;
            fine.then_some(job)
        }
    }
}
