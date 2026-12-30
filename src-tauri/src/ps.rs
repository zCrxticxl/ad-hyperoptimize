//! PowerShell / external command bridge. All WMI, service, powercfg and
//! diagnostic queries flow through here so output handling and window
//! suppression are uniform.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Upper bound for every external command, a hung powershell/WMI call must
/// not block a command worker forever. On timeout the process is killed.
const CMD_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) const WINGET_QUERY_TIMEOUT: Duration = Duration::from_secs(120);

/// Upper bound for long-running operations (winget install/upgrade, WU driver
/// download+install, DISM/SFC checks). These legitimately take minutes; the
/// short timeout must not kill them mid-operation.
const CMD_TIMEOUT_LONG: Duration = Duration::from_secs(20 * 60);

#[cfg_attr(not(windows), allow(unused_variables))]
fn configure(cmd: &mut Command) {
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
        // The elevated process inherits the environment of whoever started
        // it. Children get a fixed one for every variable that decides which
        // program or module runs (PATH, PSModulePath, SystemRoot, ...), so a
        // tampered environment cannot make an admin child load foreign code.
        cmd.envs(trusted_env(&windows_dir()));
    }
}

/// Windows directory from the API, never from `%SystemRoot%`/`%windir%`.
#[cfg(windows)]
pub fn windows_dir() -> String {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetWindowsDirectoryW(buf: *mut u16, size: u32) -> u32;
    }
    static DIR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let mut buf = [0u16; 260];
        // SAFETY: the buffer length is passed; the return value is the number
        // of characters written (0 on failure, > len if too small).
        let n = unsafe { GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() {
            r"C:\Windows".to_string()
        } else {
            String::from_utf16_lossy(&buf[..n])
        }
    })
    .clone()
}

#[cfg(not(windows))]
pub fn windows_dir() -> String {
    r"C:\Windows".to_string()
}

/// `<windows>\System32` (64-bit process: the native system directory).
pub fn system_dir() -> String {
    format!(r"{}\System32", windows_dir())
}

#[cfg(windows)]
pub(crate) fn open_environment_editor() -> Result<(), String> {
    let system = system_dir();
    // Keep the app's token: the system PATH controls are disabled when
    // the environment editor is started by the unelevated desktop shell.
    let mut command = Command::new(format!(r"{system}\rundll32.exe"));
    configure(&mut command);
    command
        .current_dir(&system)
        .arg(format!(r"{system}\sysdm.cpl,EditEnvironmentVariables"))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Absolute path of Windows PowerShell 5.1.
pub fn powershell_exe() -> String {
    format!(r"{}\WindowsPowerShell\v1.0\powershell.exe", system_dir())
}

/// The environment variables every child process gets, derived only from
/// the real Windows directory.
#[cfg_attr(not(windows), allow(dead_code))]
fn trusted_env(windows: &str) -> Vec<(&'static str, String)> {
    let sys = format!(r"{windows}\System32");
    let drive = windows.get(..2).unwrap_or("C:").to_string();
    vec![
        ("SystemRoot", windows.to_string()),
        ("windir", windows.to_string()),
        ("SystemDrive", drive),
        ("ComSpec", format!(r"{sys}\cmd.exe")),
        (
            "PATH",
            format!(r"{sys};{windows};{sys}\Wbem;{sys}\WindowsPowerShell\v1.0"),
        ),
        // Only the modules shipped with Windows; user and third-party module
        // folders are not searched.
        (
            "PSModulePath",
            format!(r"{sys}\WindowsPowerShell\v1.0\Modules"),
        ),
    ]
}

/// Wait for `child` until `timeout` elapses; kill it (with its whole process
/// tree on Windows) and return a timeout error when it does. stdout/stderr are
/// drained on side threads so a chatty child can never fill a pipe and
/// deadlock.
fn wait_with_timeout(
    child: &mut Child,
    timeout: Duration,
    terminate: impl FnMut(&mut Child) -> std::io::Result<()>,
) -> Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>), String> {
    wait_with_cancel(child, timeout, terminate, None)
}

fn wait_with_cancel(
    child: &mut Child,
    timeout: Duration,
    mut terminate: impl FnMut(&mut Child) -> std::io::Result<()>,
    external_cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>), String> {
    struct CancelOnDrop(std::sync::Arc<std::sync::atomic::AtomicBool>);
    impl Drop for CancelOnDrop {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let cancel = CancelOnDrop(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
        false,
    )));
    let t_out = child.stdout.take().map(|mut s| {
        let flag = cancel.0.clone();
        std::thread::spawn(move || read_pipe(&mut s, &flag))
    });
    let t_err = child.stderr.take().map(|mut s| {
        let flag = cancel.0.clone();
        std::thread::spawn(move || read_pipe(&mut s, &flag))
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        if external_cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::SeqCst)) {
            terminate(child).map_err(|e| format!("cancellation failed: {e}"))?;
            child
                .wait()
                .map_err(|e| format!("reaping cancelled command: {e}"))?;
            return Err("cancelled".into());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {}
            Err(e) => {
                terminate(child).map_err(|termination| {
                    format!("waiting for child failed: {e}; termination failed: {termination}")
                })?;
                let _ = child.wait(); // reap so no zombie is left behind
                return Err(format!("waiting for child failed: {e}"));
            }
        }
        if Instant::now() >= deadline {
            terminate(child).map_err(|e| format!("command timed out; termination failed: {e}"))?;
            let _ = child.wait();
            return Err(format!(
                "command timed out after {}s and was killed",
                timeout.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    };

    // Descendants can retain inherited pipes after the direct child exits.
    // The same deadline covers draining, not only the parent's lifetime.
    while t_out.as_ref().is_some_and(|h| !h.is_finished())
        || t_err.as_ref().is_some_and(|h| !h.is_finished())
    {
        if Instant::now() >= deadline
            || external_cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::SeqCst))
        {
            terminate(child)
                .map_err(|e| format!("command output timed out; termination failed: {e}"))?;
            return Err(format!(
                "command output timed out after {}s",
                timeout.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = t_out
        .map(|h| {
            h.join()
                .map_err(|_| "stdout reader panicked".to_string())?
                .map_err(|e| e.to_string())
        })
        .transpose()?
        .unwrap_or_default();
    let err = t_err
        .map(|h| {
            h.join()
                .map_err(|_| "stderr reader panicked".to_string())?
                .map_err(|e| e.to_string())
        })
        .transpose()?
        .unwrap_or_default();
    Ok((status, out, err))
}

#[cfg(windows)]
fn read_pipe<R: Read + std::os::windows::io::AsRawHandle>(
    reader: &mut R,
    cancel: &std::sync::atomic::AtomicBool,
) -> std::io::Result<Vec<u8>> {
    #[link(name = "kernel32")]
    extern "system" {
        fn PeekNamedPipe(
            handle: *mut std::ffi::c_void,
            buffer: *mut std::ffi::c_void,
            size: u32,
            read: *mut u32,
            available: *mut u32,
            left: *mut u32,
        ) -> i32;
    }
    let mut output = Vec::new();
    let mut buffer = [0u8; 8192];
    while !cancel.load(std::sync::atomic::Ordering::SeqCst) {
        let mut available = 0;
        // SAFETY: the reader owns a pipe handle; only available is written.
        let ok = unsafe {
            PeekNamedPipe(
                reader.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut available,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(109) {
                return Ok(output);
            }
            return Err(error);
        }
        if available == 0 {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let limit = (available as usize).min(buffer.len());
        let n = reader.read(&mut buffer[..limit])?;
        if n == 0 {
            return Ok(output);
        }
        output.extend_from_slice(&buffer[..n]);
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::Interrupted,
        "output drain cancelled",
    ))
}

#[cfg(not(windows))]
fn read_pipe<R: Read>(
    reader: &mut R,
    _: &std::sync::atomic::AtomicBool,
) -> std::io::Result<Vec<u8>> {
    let mut output = Vec::new();
    reader.read_to_end(&mut output)?;
    Ok(output)
}

/// Runs independent read-only queries side by side and returns the results in
/// order. Most of their time is spent waiting for a child process; the limit
/// keeps weak PCs responsive.
pub fn parallel<T: Sync, R: Send>(items: &[T], query: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let worker = || {
        let mut done = Vec::new();
        while let Some((i, item)) = {
            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            items.get(i).map(|item| (i, item))
        } {
            done.push((i, query(item)));
        }
        done
    };
    let mut results: Vec<(usize, R)> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..items.len().min(6)).map(|_| s.spawn(worker)).collect();
        threads
            .into_iter()
            .flat_map(|t| t.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    });
    results.sort_by_key(|(i, _)| *i);
    results.into_iter().map(|(_, r)| r).collect()
}

/// Forces UTF-8 stdout/stderr for every PowerShell child: localized Windows
/// uses legacy code pages (CP1252, CP936, ...), which would turn every
/// non-ASCII byte into U+FFFD in from_utf8_lossy decoding.
const PS_UTF8_PROLOGUE: &str = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; ";

/// Spawn `cmd` with piped output, enforce `timeout`, return (stdout, stderr).
fn run_checked(
    cmd: &mut Command,
    what: &str,
    timeout: Duration,
) -> Result<(String, String), String> {
    let (status, out, err) = run_captured(cmd, what, timeout)?;
    if status.success() {
        Ok((out, err))
    } else {
        Err(if err.trim().is_empty() {
            format!("{what} exited with {status}")
        } else {
            err
        })
    }
}

fn run_captured(
    cmd: &mut Command,
    what: &str,
    timeout: Duration,
) -> Result<(std::process::ExitStatus, String, String), String> {
    run_captured_cancel(cmd, what, timeout, None)
}

fn run_captured_cancel(
    cmd: &mut Command,
    what: &str,
    timeout: Duration,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(std::process::ExitStatus, String, String), String> {
    let trace = crate::activity::Trace::begin(cmd);
    let result = run_captured_traced(cmd, what, timeout, cancel, &trace);
    trace.finish(&result);
    result
}

fn run_captured_traced(
    cmd: &mut Command,
    what: &str,
    timeout: Duration,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    trace: &crate::activity::Trace,
) -> Result<(std::process::ExitStatus, String, String), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000 | 0x0000_0004); // NO_WINDOW | SUSPENDED
    }
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{what} spawn: {e}"))?;
    trace.spawned(child.id());
    #[cfg(windows)]
    let job = crate::processjob::contain_and_resume(&mut child)?;
    #[cfg(windows)]
    let terminate = |_: &mut Child| job.terminate();
    #[cfg(not(windows))]
    let terminate = |child: &mut Child| child.kill();
    let (status, out, err) = if let Some(flag) = cancel {
        wait_with_cancel(&mut child, timeout, terminate, Some(flag))?
    } else {
        wait_with_timeout(&mut child, timeout, terminate)?
    };
    Ok((
        status,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
    ))
}

/// Run a PowerShell script, return stdout. Errors carry stderr.
pub fn run(script: &str) -> Result<String, String> {
    run_with(script, CMD_TIMEOUT)
}

fn powershell_command(script: &str) -> Command {
    let mut cmd = Command::new(powershell_exe());
    // Inline commands do not require overriding the user's script-file policy.
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        &format!("{PS_UTF8_PROLOGUE}{script}"),
    ]);
    configure(&mut cmd);
    cmd
}

/// Bounded diagnostics only. Cancellation terminates the entire contained job.
pub(crate) fn run_cancellable(
    script: &str,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    let mut cmd = powershell_command(script);
    let (status, out, err) = run_captured_cancel(
        &mut cmd,
        "network diagnostic",
        Duration::from_secs(60),
        Some(cancel),
    )?;
    if status.success() {
        Ok(out)
    } else {
        Err(format!("network diagnostic failed ({status}): {err}"))
    }
}

/// Like [`run`], but the status of the script's last command does not
/// decide success. `powershell -Command` exits 1 whenever its last command
/// set `$?` to false, even under `-ErrorAction SilentlyContinue` (e.g.
/// removing a value that is already absent). Terminating errors still fail.
/// Callers must read the result back from Windows afterwards.
pub fn run_settled(script: &str) -> Result<String, String> {
    run(&settled(script))
}

fn settled(script: &str) -> String {
    format!("{script}\n$null = $null")
}

/// Like [`run`], but with the long timeout for operations that legitimately
/// take minutes (winget install/upgrade, WU driver install, DISM/SFC checks).
pub fn run_long(script: &str) -> Result<String, String> {
    run_with(script, CMD_TIMEOUT_LONG)
}

/// Run a PowerShell pipeline and parse `ConvertTo-Json` output.
/// The script is wrapped in `$( … )` so multi-line scripts (try/catch blocks,
/// loops) pipe their collected output into ConvertTo-Json without producing
/// an EmptyPipeElement parse error.
pub fn run_json(script: &str) -> Result<serde_json::Value, String> {
    run_json_with(script, CMD_TIMEOUT)
}

/// Like [`run_json`], but with the long timeout for minutes-long operations.
pub fn run_json_long(script: &str) -> Result<serde_json::Value, String> {
    run_json_with(script, CMD_TIMEOUT_LONG)
}

pub(crate) fn run_json_with(script: &str, timeout: Duration) -> Result<serde_json::Value, String> {
    // Force invariant culture: German/French locales emit "15,625" → invalid JSON.
    // The wrapper pipes through ConvertTo-Json for scripts that output bare PS objects.
    // Scripts that call ConvertTo-Json *themselves* get double-wrapped into a JSON string;
    // we detect that case and transparently unwrap it.
    let s = run_with(
        &format!(
            "[System.Threading.Thread]::CurrentThread.CurrentCulture = \
             [System.Globalization.CultureInfo]::InvariantCulture; \
             $ProgressPreference='SilentlyContinue'; $(\n{script}\n) | ConvertTo-Json -Depth 6 -Compress"
        ),
        timeout,
    )?;
    let t = s.trim();
    if t.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    let v = serde_json::from_str::<serde_json::Value>(t).map_err(|e| format!("json parse: {e}"))?;
    // If the inner script already called ConvertTo-Json, the outer wrapper re-encoded it
    // as a JSON string (e.g. `"{ ... }"`). Unwrap that extra layer.
    if let Some(inner_str) = v.as_str() {
        match serde_json::from_str(inner_str) {
            Ok(inner) => Ok(inner),
            Err(e) if inner_str.trim_start().starts_with(['{', '[', '"']) => {
                Err(format!("json parse inner: {e}"))
            }
            // Native command text is already a valid JSON string. It need not
            // itself be a JSON document, unlike an explicitly serialized object.
            Err(_) => Ok(v),
        }
    } else {
        Ok(v)
    }
}

fn run_with(script: &str, timeout: Duration) -> Result<String, String> {
    let mut cmd = powershell_command(script);
    run_checked(&mut cmd, "powershell", timeout)
        .map(|(out, _)| out)
        .map_err(|e| error_messages(&e))
}

/// Windows PowerShell adds the script position, the source line and the error
/// class to every message. Only the messages help people; the activity log
/// keeps the complete text.
fn error_messages(stderr: &str) -> String {
    let lines: Vec<&str> = stderr.lines().map(str::trim).collect();
    let mut messages: Vec<&str> = Vec::new();
    let mut in_details = false;
    for (i, line) in lines.iter().enumerate() {
        if line.is_empty() {
            in_details = false;
            continue;
        }
        // The position line ("In Zeile:1 Zeichen:5") is localized; the "+ "
        // source line after it is not.
        let position = line.contains(|c: char| c.is_ascii_digit())
            && line.contains(':')
            && lines.get(i + 1).is_some_and(|next| next.starts_with("+ "));
        if position && !messages.is_empty() {
            in_details = true;
        }
        if !in_details {
            messages.push(line);
        }
    }
    if messages.is_empty() {
        stderr.trim().to_string()
    } else {
        messages.join(" ")
    }
}

/// Run an arbitrary executable (reg.exe, powercfg, driverquery, schtasks...).
pub fn exec(exe: &str, args: &[&str]) -> Result<String, String> {
    exec_with(exe, args, CMD_TIMEOUT)
}

/// Like [`exec`], but with the long timeout for minutes-long operations.
pub fn exec_long(exe: &str, args: &[&str]) -> Result<String, String> {
    exec_with(exe, args, CMD_TIMEOUT_LONG)
}

fn exec_with(exe: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut cmd = Command::new(exe);
    cmd.args(args);
    configure(&mut cmd);
    run_checked(&mut cmd, exe, timeout).map(|(out, _)| out)
}

/// Run an executable with the long timeout, returning the exit status plus
/// stdout/stderr regardless of success. Used by callers that must inspect
/// output even on failure (winget/pnputil write errors to stdout, not
/// stderr). On timeout the whole process tree is killed.
pub fn exec_capture(
    exe: &str,
    args: &[&str],
) -> Result<(std::process::ExitStatus, String, String), String> {
    exec_capture_with(exe, args, CMD_TIMEOUT_LONG)
}

pub(crate) fn exec_capture_with(
    exe: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<(std::process::ExitStatus, String, String), String> {
    let mut cmd = Command::new(exe);
    cmd.args(args);
    configure(&mut cmd);
    run_captured(&mut cmd, exe, timeout)
}

/// True when the process runs elevated.
pub fn is_admin() -> bool {
    run("([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)")
        .map(|s| s.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Validate an identifier/name/path that will be interpolated into a
/// PowerShell script. Rejects every character that has meaning inside PS
/// single or double quotes (`'`, `"`, `$`, backtick), plus control chars,
/// so a validated value is safe to embed in either quoting style. All other
/// Unicode (umlauts, CJK, …) is allowed, PS strings are UTF-16.
///
/// PowerShell also treats the typographic quotes U+2018..=U+201B as single
/// quotes and U+201C..=U+201E as double quotes, so the whole U+2018..=U+201F
/// block is rejected too (`'a’; calc; ‘b'` would otherwise break out of a
/// single-quoted literal).
pub fn is_safe_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.chars().all(|c| {
            !c.is_control() && !matches!(c, '\'' | '"' | '$' | '`' | '\u{2018}'..='\u{201F}')
        })
}

/// True for every code point PowerShell's tokenizer accepts as a single-quote
/// delimiter: ASCII `'` plus U+2018, U+2019, U+201A and U+201B.
fn is_ps_single_quote(c: char) -> bool {
    matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}')
}

/// Quote `s` as a PowerShell single-quoted string literal. Inside a
/// single-quoted literal the only special characters are the quote
/// delimiters; each one (ASCII or typographic) is doubled, which PowerShell
/// reads back as that one literal character. Nothing inside a single-quoted
/// literal is expanded (`$`, backtick and `$(…)` stay inert).
pub fn quote_single(s: &str) -> String {
    format!("'{}'", escape_single(s))
}

/// The inside of a PowerShell single-quoted string: every character PowerShell
/// accepts as a single quote (ASCII and U+2018..U+201B) is doubled.
pub fn escape_single(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if is_ps_single_quote(c) {
            out.push(c);
        }
        out.push(c);
    }
    out
}

/// Like [`is_safe_ident`], but additionally rejects `\`/`/` so the value can
/// also be used as a single registry subkey name without escaping the key
/// hierarchy.
pub fn is_safe_regkey_name(s: &str) -> bool {
    is_safe_ident(s) && !s.contains(['\\', '/'])
}

/// Only use WinGet from the registered Windows App Installer package, not
/// PATH or an app execution alias. Resolve again so Retry works after App
/// Installer is installed or updated without restarting this application.
pub fn winget_exe() -> Result<String, String> {
    resolve_winget().ok_or_else(|| {
        "WinGet is unavailable. Install or update Microsoft App Installer, then retry.".into()
    })
}

#[cfg(windows)]
fn resolve_winget() -> Option<String> {
    let pf: String = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion")
        .ok()?
        .get_value("ProgramFilesDir")
        .ok()?;
    for all in ["", " -AllUsers"] {
        let Ok(out) = run(&format!(
            "(Get-AppxPackage{all} -Name Microsoft.DesktopAppInstaller -ErrorAction SilentlyContinue | \
             Sort-Object Version -Descending | Select-Object -First 1).InstallLocation"
        )) else {
            continue;
        };
        if let Some(exe) = winget_exe_in(out.trim(), &pf) {
            if std::path::Path::new(&exe).is_file() {
                return Some(exe);
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn resolve_winget() -> Option<String> {
    None
}

/// `<location>\winget.exe` when `location` is a package folder directly
/// below `<program_files>\WindowsApps` (single line, no traversal).
fn winget_exe_in(location: &str, program_files: &str) -> Option<String> {
    let loc = location.trim_end_matches('\\');
    let base = format!("{}\\WindowsApps\\", program_files.trim_end_matches('\\'));
    let pkg = loc
        .get(..base.len())
        .filter(|p| p.eq_ignore_ascii_case(&base))
        .map(|_| &loc[base.len()..])?;
    let valid = program_files
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        && program_files.get(1..3) == Some(":\\")
        && !program_files.contains('%')
        && !pkg.is_empty()
        && !pkg.contains(['\\', '/', ':'])
        && pkg != ".."
        && pkg != "."
        && !loc.chars().any(char::is_control);
    valid.then(|| format!("{loc}\\winget.exe"))
}

/// True for a canonical 8-4-4-4-12 GUID string. Used to extract GUIDs from
/// localized command output (powercfg /getactivescheme, …) where the header
/// text is language-dependent but the GUID itself is not.
pub fn is_guid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b[8] == b'-'
        && b[13] == b'-'
        && b[18] == b'-'
        && b[23] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, &c)| i == 8 || i == 13 || i == 18 || i == 23 || c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn json_bridge_preserves_native_text_and_unwraps_serialized_objects() {
        assert_eq!(
            super::run_json("'Power Scheme GUID: example (Balanced)'").unwrap(),
            serde_json::json!("Power Scheme GUID: example (Balanced)")
        );
        assert_eq!(
            super::run_json("@{ answer=42 } | ConvertTo-Json -Compress").unwrap(),
            serde_json::json!({ "answer": 42 })
        );
        assert_eq!(
            super::run_json("'plain text' | ConvertTo-Json -Compress").unwrap(),
            serde_json::json!("plain text")
        );
        assert!(super::run_json("'{invalid json}'")
            .unwrap_err()
            .contains("json parse inner"));
        for (script, expected) in [
            ("42 | ConvertTo-Json -Compress", serde_json::json!(42)),
            ("$true | ConvertTo-Json -Compress", serde_json::json!(true)),
            ("$null | ConvertTo-Json -Compress", serde_json::Value::Null),
        ] {
            assert_eq!(super::run_json(script).unwrap(), expected);
        }
    }
    #[test]
    fn inline_commands_preserve_script_without_policy_override() {
        let script = "Get-MpComputerStatus; 'spaces and $quotes'";
        let command = super::powershell_command(script);
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();
        assert_eq!(
            args,
            [
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!("{}{script}", super::PS_UTF8_PROLOGUE),
            ]
        );
    }

    #[test]
    fn settled_script_ends_with_a_succeeding_statement() {
        assert_eq!(
            super::settled("Remove-ItemProperty x y -EA SilentlyContinue"),
            "Remove-ItemProperty x y -EA SilentlyContinue\n$null = $null"
        );
    }

    use super::{is_safe_ident, is_safe_regkey_name, quote_single, trusted_env, winget_exe_in};

    #[test]
    fn children_get_an_environment_from_the_windows_dir_only() {
        let env = trusted_env(r"D:\WINDOWS");
        let get = |k: &str| {
            env.iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.clone())
                .unwrap()
        };
        assert_eq!(get("SystemRoot"), r"D:\WINDOWS");
        assert_eq!(get("windir"), r"D:\WINDOWS");
        assert_eq!(get("SystemDrive"), "D:");
        assert_eq!(get("ComSpec"), r"D:\WINDOWS\System32\cmd.exe");
        let path = get("PATH");
        assert!(path.starts_with(r"D:\WINDOWS\System32;"));
        assert!(
            path.split(';').all(|p| p.starts_with(r"D:\WINDOWS")),
            "{path}"
        );
        assert_eq!(
            get("PSModulePath"),
            r"D:\WINDOWS\System32\WindowsPowerShell\v1.0\Modules"
        );
        assert!(
            super::powershell_exe().ends_with(r"\System32\WindowsPowerShell\v1.0\powershell.exe")
        );
    }

    #[test]
    fn winget_location_must_be_a_windowsapps_package() {
        let pf = r"C:\Program Files";
        let loc = r"C:\Program Files\WindowsApps\Microsoft.DesktopAppInstaller_1.24.25200.0_x64__8wekyb3d8bbwe";
        assert_eq!(winget_exe_in(loc, pf), Some(format!(r"{loc}\winget.exe")));
        assert_eq!(
            winget_exe_in(&loc.to_lowercase(), pf),
            Some(format!(r"{}\winget.exe", loc.to_lowercase()))
        );
        for bad in [
            "",
            r"C:\Program Files\WindowsApps",
            r"C:\Program Files\WindowsApps\",
            r"C:\Users\me\AppData\Local\Microsoft\WindowsApps\x",
            r"C:\Program Files\WindowsApps\..",
            r"C:\Program Files\WindowsApps\a\..\..\evil",
            r"C:\Program Files\WindowsAppsX\pkg",
            "C:\\Program Files\\WindowsApps\\pkg\nC:\\evil",
            r"D:\Program Files\WindowsApps\pkg",
        ] {
            assert_eq!(winget_exe_in(bad, pf), None, "should reject {bad:?}");
        }
        assert_eq!(winget_exe_in(loc, ""), None);
        for base in [r"%Drive%\Apps", "relative", r"\\server\share"] {
            assert_eq!(
                winget_exe_in(&format!(r"{base}\WindowsApps\pkg"), base),
                None
            );
        }
    }
    use super::{run_checked, wait_with_timeout};
    use std::process::{Command, Stdio};
    use std::time::Duration;
    #[cfg(windows)]
    use std::time::Instant;

    #[test]
    fn safe_idents_are_accepted() {
        assert!(is_safe_ident("Spooler"));
        assert!(is_safe_ident("Ethernet 2"));
        assert!(is_safe_ident(r"\Microsoft\Windows\Defrag\ScheduledDefrag"));
        assert!(is_safe_ident("Discord.Discord"));
        assert!(is_safe_ident("{381b4222-f694-41f0-9685-ff5bb260df2e}"));
        assert!(is_safe_ident(
            r"HKLM:\SOFTWARE\Classes\*\shellex\ContextMenuHandlers\Sharing"
        ));
        assert!(is_safe_ident("game.exe"));
        // `;` and `|` are inert inside PS quotes; non-ASCII is valid UTF-16.
        assert!(is_safe_ident("foo; bar"));
        assert!(is_safe_ident("Mein Energiesparplan"));
        assert!(is_safe_ident("C:\\Benutzer\\Müller\\Seite.dat"));
        assert!(is_safe_ident("日本語の設定"));
    }

    #[test]
    fn ps_breakouts_are_rejected() {
        assert!(!is_safe_ident("foo'"));
        assert!(!is_safe_ident("foo' ; calc"));
        assert!(!is_safe_ident("foo\""));
        assert!(!is_safe_ident("$(calc)"));
        assert!(!is_safe_ident("foo`n"));
        assert!(!is_safe_ident(""));
        assert!(!is_safe_ident(&"x".repeat(257)));
        assert!(!is_safe_ident("foo\nbar"));
        assert!(!is_safe_ident("foo\rbar"));
    }

    #[test]
    fn unicode_quote_breakouts_are_rejected() {
        // PowerShell treats U+2018..U+201B as `'` and U+201C..U+201E as `"`.
        for q in ['\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'] {
            assert!(!is_safe_ident(&format!(
                "a{q}; Write-Output INJECTED; {q}b"
            )));
            assert!(!is_safe_regkey_name(&format!("a{q}b")));
        }
        for q in ['\u{201C}', '\u{201D}', '\u{201E}', '\u{201F}'] {
            assert!(!is_safe_ident(&format!("a{q}b")));
            assert!(!is_safe_regkey_name(&format!("a{q}b")));
        }
        // Neighbouring typographic punctuation stays allowed.
        assert!(is_safe_ident("a\u{2014}b")); // em dash
        assert!(is_safe_ident("a\u{2020}b")); // dagger
    }

    #[test]
    fn quote_single_doubles_every_single_quote_form() {
        assert_eq!(quote_single("abc"), "'abc'");
        assert_eq!(quote_single(""), "''");
        assert_eq!(quote_single("it's"), "'it''s'");
        assert_eq!(quote_single("a\u{2019}b"), "'a\u{2019}\u{2019}b'");
        assert_eq!(
            quote_single("\u{2018}\u{2019}\u{201A}\u{201B}"),
            "'\u{2018}\u{2018}\u{2019}\u{2019}\u{201A}\u{201A}\u{201B}\u{201B}'"
        );
        // `$`, backtick and double quotes are inert inside single quotes.
        assert_eq!(quote_single("$(calc)`\""), "'$(calc)`\"'");
        // The verified breakout payload stays a single literal.
        assert_eq!(
            quote_single("a\u{2019}; Write-Output 'INJECTED'; \u{2018}b"),
            "'a\u{2019}\u{2019}; Write-Output ''INJECTED''; \u{2018}\u{2018}b'"
        );
    }

    #[test]
    fn regkey_names_reject_separators() {
        assert!(is_safe_regkey_name("chrome.exe"));
        assert!(is_safe_regkey_name("My App (x64).exe"));
        assert!(is_safe_regkey_name("WLAN-Treiber"));
        assert!(!is_safe_regkey_name(r"a\b"));
        assert!(!is_safe_regkey_name("a/b"));
        assert!(!is_safe_regkey_name(""));
    }

    #[cfg(windows)]
    #[test]
    #[allow(clippy::zombie_processes)] // This fixture must exit before its descendant to test containment.
    fn inherited_pipe_helper() {
        match std::env::var("AD_PIPE_HELPER").as_deref() {
            Ok("parent") => {
                let _child = Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "ps::tests::inherited_pipe_helper", "--nocapture"])
                    .env("AD_PIPE_HELPER", "holder")
                    .stdout(Stdio::inherit())
                    .stderr(Stdio::inherit())
                    .spawn()
                    .unwrap();
            }
            Ok("holder") => {
                std::thread::sleep(Duration::from_secs(2));
                if let Some(path) = std::env::var_os("AD_PIPE_MARKER") {
                    std::fs::write(path, "escaped").unwrap();
                }
            }
            _ => {}
        }
    }

    #[cfg(windows)]
    #[test]
    fn inherited_pipe_drain_obeys_deadline_after_parent_exit() {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "ps::tests::inherited_pipe_helper", "--nocapture"])
            .env("AD_PIPE_HELPER", "parent")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.wait().unwrap();
        let start = Instant::now();
        let error =
            wait_with_timeout(&mut child, Duration::from_millis(100), |_| Ok(())).unwrap_err();
        assert!(error.contains("output timed out"), "{error}");
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[cfg(windows)]
    #[test]
    fn checked_command_timeout_terminates_orphaned_descendant() {
        let marker = std::env::temp_dir().join(format!("ad-pipe-marker-{}", rand::random::<u64>()));
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "ps::tests::inherited_pipe_helper", "--nocapture"])
            .env("AD_PIPE_HELPER", "parent")
            .env("AD_PIPE_MARKER", &marker);
        let error =
            run_checked(&mut command, "test helper", Duration::from_millis(500)).unwrap_err();
        assert!(error.contains("timed out"), "{error}");
        std::thread::sleep(Duration::from_millis(2200));
        assert!(!marker.exists(), "descendant escaped command lifetime");
    }

    #[cfg(windows)]
    #[test]
    fn explicit_cancellation_terminates_a_contained_command() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = cancel.clone();
        let worker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            signal.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let result = super::run_cancellable("Start-Sleep -Seconds 30; 'must not finish'", &cancel);
        worker.join().unwrap();
        assert_eq!(result.unwrap_err(), "cancelled");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    // wait_with_timeout / run_checked are the heart of the PS bridge: output
    // must be captured (piped) and a hung child must be killed on timeout.
    // `sh` only exists on non-Windows dev hosts, the production powershell
    // path is verified on Windows; these guard the generic logic here.
    #[cfg(not(windows))]
    #[test]
    fn wait_with_timeout_captures_output() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo hello; echo oops >&2; exit 0"]);
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (status, out, err) =
            wait_with_timeout(&mut child, Duration::from_secs(10), |c| c.kill()).unwrap();
        assert!(status.success());
        assert_eq!(String::from_utf8_lossy(&out).trim(), "hello");
        assert_eq!(String::from_utf8_lossy(&err).trim(), "oops");
    }

    #[cfg(not(windows))]
    #[test]
    fn wait_with_timeout_kills_on_timeout() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "sleep 30; echo done"]);
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let err =
            wait_with_timeout(&mut child, Duration::from_millis(300), |c| c.kill()).unwrap_err();
        assert!(err.contains("timed out"), "unexpected error: {err}");
    }

    #[test]
    fn powershell_errors_keep_every_message_without_script_details() {
        let raw = "Get-Item : Der Pfad \"C:\\x\" kann nicht\r\ngefunden werden.\r\nIn Zeile:1 Zeichen:1\r\n+ Get-Item C:\\x\r\n+ ~~~~\r\n    + CategoryInfo          : ObjectNotFound: (C:\\x:String) [Get-Item]\r\n   , ItemNotFoundException\r\n    + FullyQualifiedErrorId : PathNotFound\r\n \r\nmy message\r\nAt line:1 char:34\r\n+ throw 'my message'\r\n    + CategoryInfo : OperationStopped\r\n \r\n";
        assert_eq!(
            super::error_messages(raw),
            "Get-Item : Der Pfad \"C:\\x\" kann nicht gefunden werden. my message"
        );
        assert_eq!(super::error_messages("plain text\r\n"), "plain text");
        assert_eq!(super::error_messages("Port 80: closed"), "Port 80: closed");
    }

    #[cfg(windows)]
    #[test]
    fn a_thrown_powershell_error_is_only_its_message() {
        assert_eq!(super::run("throw 'my message'").unwrap_err(), "my message");
    }

    #[cfg(not(windows))]
    #[test]
    fn run_checked_pipes_and_captures() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "printf captured; printf erred >&2; exit 0"]);
        let (out, err) = run_checked(&mut cmd, "sh", Duration::from_secs(10)).unwrap();
        assert_eq!(out, "captured");
        assert_eq!(err, "erred");
    }
}
