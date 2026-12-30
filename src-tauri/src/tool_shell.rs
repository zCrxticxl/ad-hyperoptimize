use windows::core::{Interface, BSTR};
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;

// Shell dialogs require an STA. Use a short-lived thread rather than changing
// the apartment of a Tauri worker that may later serve unrelated commands.
fn apartment<T: Send + 'static>(
    f: impl FnOnce() -> windows::core::Result<T> + Send + 'static,
) -> Result<T, String> {
    std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = f();
        CoUninitialize();
        result
    })
    .join()
    .map_err(|_| "Shell worker stopped.".to_string())?
    .map_err(|e| e.to_string())
}

pub fn pick(folder: bool, owner: isize) -> Result<Option<String>, String> {
    apartment(move || unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options =
            dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_PATHMUSTEXIST;
        options |= if folder {
            FOS_PICKFOLDERS
        } else {
            FOS_FILEMUSTEXIST
        };
        dialog.SetOptions(options)?;
        if let Err(e) = dialog.Show(Some(windows::Win32::Foundation::HWND(owner as _))) {
            if e.code() == windows::core::HRESULT::from_win32(1223) {
                return Ok(None);
            }
            return Err(e);
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let value = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(Some(value?))
    })
}

pub fn open(page: &str) -> Result<(), String> {
    if page == "environment" {
        return crate::ps::open_environment_editor();
    }
    let (exe, args) = match page {
        "chrome" => ("chrome.exe", "chrome://settings/clearBrowserData"),
        "edge" => ("msedge.exe", "edge://settings/clearBrowserData"),
        "brave" => ("brave.exe", "brave://settings/clearBrowserData"),
        "firefox" => ("firefox.exe", "about:preferences#privacy"),
        _ => return Err("Unknown settings page.".into()),
    };
    launch_desktop(exe.to_owned(), args)
}

pub(crate) fn launch_desktop(exe: String, args: &'static str) -> Result<(), String> {
    // Ask the desktop Explorer to launch the program with its normal token,
    // never start a user-registered browser inside the elevated optimizer.
    apartment(move || unsafe {
        let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let empty = VARIANT::default();
        let desktop = shell.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH)?;
        let provider: IServiceProvider = desktop.cast()?;
        let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
        let view: IShellFolderViewDual = browser
            .QueryActiveShellView()?
            .GetItemObject(SVGIO_BACKGROUND)?;
        let dispatch: IShellDispatch2 = view.Application()?.cast()?;
        dispatch.ShellExecute(
            &BSTR::from(exe.as_str()),
            &VARIANT::from(args),
            &empty,
            &empty,
            &VARIANT::from(1i32),
        )
    })
}
