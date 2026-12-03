#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TransportKey {
    Toggle,
    Resume,
    Retrigger,
    SetCursor,
    Record,
    Arm,
    ReturnToArrangement,
}

#[cfg(windows)]
mod native {
    use super::TransportKey;
    use std::{cell::RefCell, collections::VecDeque, ptr};
    use windows_sys::Win32::{
        Foundation::{LPARAM, LRESULT, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::KeyboardAndMouse::{
                GetKeyState, VK_CONTROL, VK_F9, VK_F10, VK_MENU, VK_SHIFT, VK_SPACE,
            },
            WindowsAndMessaging::{
                CallNextHookEx, GA_ROOT, GetAncestor, GetClassNameW, HHOOK, MSG, PM_REMOVE,
                SetWindowsHookExW, UnhookWindowsHookEx, WH_GETMESSAGE, WM_KEYDOWN, WM_NULL,
                WM_SYSKEYDOWN,
            },
        },
    };

    thread_local! {
        static COMMANDS: RefCell<VecDeque<TransportKey>> = const { RefCell::new(VecDeque::new()) };
    }

    pub(crate) struct NativeTransport(HHOOK);

    impl NativeTransport {
        pub fn new() -> Option<Self> {
            // Install on the UI thread so keystrokes in other apps are outside its scope.
            let hook = unsafe {
                SetWindowsHookExW(
                    WH_GETMESSAGE,
                    Some(route_message),
                    ptr::null_mut(),
                    GetCurrentThreadId(),
                )
            };
            (!hook.is_null()).then_some(Self(hook))
        }

        pub fn drain(&self) -> VecDeque<TransportKey> {
            COMMANDS.with(|commands| commands.take())
        }
    }

    impl Drop for NativeTransport {
        fn drop(&mut self) {
            unsafe { UnhookWindowsHookEx(self.0) };
            COMMANDS.with(|commands| commands.borrow_mut().clear());
        }
    }

    unsafe extern "system" fn route_message(code: i32, action: WPARAM, data: LPARAM) -> LRESULT {
        if code >= 0 && action == PM_REMOVE as WPARAM && data != 0 {
            // WH_GETMESSAGE gives this callback a writable MSG for the message being dequeued.
            let message = unsafe { &mut *(data as *mut MSG) };
            if matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN)
                && !message.hwnd.is_null()
                && matches!(message.wParam as u16, VK_SPACE | VK_F9 | VK_F10)
                && let Some(command) = editor_command(message)
            {
                if message.lParam & (1 << 30) == 0 {
                    COMMANDS.with(|commands| {
                        let mut commands = commands.borrow_mut();
                        if commands.len() < 32 {
                            commands.push_back(command);
                        }
                    });
                }
                // Consume the key before TranslateMessage can generate a space character.
                message.message = WM_NULL;
            }
        }
        unsafe { CallNextHookEx(ptr::null_mut(), code, action, data) }
    }

    fn editor_command(message: &MSG) -> Option<TransportKey> {
        let mut root_class = [0u16; 40];
        let count = unsafe {
            let root = GetAncestor(message.hwnd, GA_ROOT);
            GetClassNameW(root, root_class.as_mut_ptr(), root_class.len() as i32)
        };
        // This is the parent window class created by vst3-host's PluginWindow on this thread.
        if count <= 0
            || String::from_utf16_lossy(&root_class[..count as usize]) != "VST3PluginWindow"
        {
            return None;
        }
        let mut child_class = [0u16; 64];
        let count = unsafe {
            GetClassNameW(
                message.hwnd,
                child_class.as_mut_ptr(),
                child_class.len() as i32,
            )
        };
        let class =
            String::from_utf16_lossy(&child_class[..count.max(0) as usize]).to_ascii_lowercase();
        let alt = unsafe { GetKeyState(i32::from(VK_MENU)) < 0 };
        let ctrl = unsafe { GetKeyState(i32::from(VK_CONTROL)) < 0 };
        let shift = unsafe { GetKeyState(i32::from(VK_SHIFT)) < 0 };
        let edit = class == "edit" || class.contains("richedit") || class == "combobox";
        match (message.wParam as u16, ctrl, shift, alt, edit) {
            (VK_SPACE, false, false, false, false) => Some(TransportKey::Toggle),
            (VK_SPACE, false, true, false, false) => Some(TransportKey::Resume),
            (VK_SPACE, true, false, false, false) => Some(TransportKey::Retrigger),
            (VK_SPACE, true, true, false, false) => Some(TransportKey::SetCursor),
            (VK_F9, false, false, false, _) => Some(TransportKey::Record),
            (VK_F9, false, true, false, _) => Some(TransportKey::Arm),
            (VK_F10, false, false, false, _) => Some(TransportKey::ReturnToArrangement),
            _ => None,
        }
    }
}

#[cfg(windows)]
pub(crate) use native::NativeTransport;
