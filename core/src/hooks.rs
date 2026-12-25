//! Low-level input hooks on a thread of their own.
//!
//! Windows holds back every mouse move and key press, for every program, until each hook has
//! answered. On a thread that also draws, the whole PC would wait for our frames.

use std::sync::{mpsc, OnceLock};
use windows::core::{Error, Result};
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, HHOOK,
    HOOKPROC, MSG, PM_NOREMOVE, WINDOWS_HOOK_ID, WM_APP,
};

struct Request {
    kind: WINDOWS_HOOK_ID,
    callback: HOOKPROC,
    answer: mpsc::Sender<isize>,
}

/// Like `SetWindowsHookExW` for a global low-level hook. Remove it with `UnhookWindowsHookEx`.
pub fn install(kind: WINDOWS_HOOK_ID, callback: HOOKPROC) -> Result<HHOOK> {
    static THREAD: OnceLock<u32> = OnceLock::new();
    let thread = *THREAD.get_or_init(|| {
        let (ready, started) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("rustbar-hooks".into())
            .spawn(move || unsafe { serve(ready) });
        started.recv().unwrap_or(0)
    });
    let failed = || Error::from_hresult(E_FAIL);
    let (answer, reply) = mpsc::channel();
    let request = Box::into_raw(Box::new(Request {
        kind,
        callback,
        answer,
    }));
    if let Err(e) =
        unsafe { PostThreadMessageW(thread, WM_APP, WPARAM(0), LPARAM(request as isize)) }
    {
        drop(unsafe { Box::from_raw(request) });
        return Err(e);
    }
    match reply.recv().map_err(|_| failed())? {
        0 => Err(failed()),
        hook => Ok(HHOOK(hook as *mut _)),
    }
}

unsafe fn serve(ready: mpsc::Sender<u32>) {
    let mut msg = MSG::default();
    // Creates this thread's message queue, so requests can be posted to it.
    let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);
    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    let _ = ready.send(GetCurrentThreadId());
    while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
        if msg.hwnd.0.is_null() && msg.message == WM_APP {
            let request = Box::from_raw(msg.lParam.0 as *mut Request);
            let module = GetModuleHandleW(None).unwrap_or_default();
            let hook = SetWindowsHookExW(request.kind, request.callback, module, 0);
            let _ = request.answer.send(hook.map_or(0, |h| h.0 as isize));
        } else {
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, UnhookWindowsHookEx, WH_MOUSE_LL,
    };

    unsafe extern "system" fn pass(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        CallNextHookEx(HHOOK::default(), code, w, l)
    }

    #[test]
    fn a_hook_can_be_removed_from_another_thread() {
        let hook = install(WH_MOUSE_LL, Some(pass)).expect("installed");
        unsafe { UnhookWindowsHookEx(hook) }.expect("removed");
    }
}
