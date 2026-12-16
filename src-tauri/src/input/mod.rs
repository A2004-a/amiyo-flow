use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForegroundWindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub process_name: String,
}

#[cfg(target_os = "windows")]
pub mod win_impl {
    use super::ForegroundWindowInfo;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::thread::sleep;
    use std::time::Duration;
    use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
        OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::ProcessStatus::GetModuleBaseNameW;
    use windows::Win32::System::Threading::{
        AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_CONTROL, VK_RETURN, VK_SHIFT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, IsWindow,
        SendMessageW, SetForegroundWindow, WM_CANCELMODE,
    };

    const CF_UNICODETEXT: u32 = 13;

    pub fn get_foreground_window() -> Option<ForegroundWindowInfo> {
        unsafe {
            let mut hwnd = GetForegroundWindow();
            if hwnd.0 == (0 as _) {
                for _ in 0..3 {
                    sleep(Duration::from_millis(15));
                    hwnd = GetForegroundWindow();
                    if hwnd.0 != (0 as _) {
                        break;
                    }
                }
            }
            if hwnd.0 == (0 as _) {
                return None;
            }

            // Window title
            let mut title_buf = [0u16; 512];
            let len = GetWindowTextW(hwnd, &mut title_buf);
            let title = if len > 0 {
                OsString::from_wide(&title_buf[..len as usize])
                    .to_string_lossy()
                    .into_owned()
            } else {
                "Unknown Window".to_string()
            };

            // Process name
            let mut process_id = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut process_id));

            let process_name = if process_id != 0 {
                if let Ok(process_handle) =
                    OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id)
                {
                    let mut proc_buf = [0u16; 512];
                    let mut size = proc_buf.len() as u32;
                    let success = QueryFullProcessImageNameW(
                        process_handle,
                        PROCESS_NAME_FORMAT(0),
                        windows::core::PWSTR(proc_buf.as_mut_ptr()),
                        &mut size,
                    );

                    let p_name = if success.is_ok() && size > 0 {
                        let full_path = OsString::from_wide(&proc_buf[..size as usize])
                            .to_string_lossy()
                            .into_owned();
                        std::path::Path::new(&full_path)
                            .file_name()
                            .and_then(|f| f.to_str())
                            .map(|s| s.to_string())
                    } else {
                        let mut base_buf = [0u16; 260];
                        let b_len = GetModuleBaseNameW(process_handle, None, &mut base_buf);
                        if b_len > 0 {
                            Some(
                                OsString::from_wide(&base_buf[..b_len as usize])
                                    .to_string_lossy()
                                    .into_owned(),
                            )
                        } else {
                            None
                        }
                    };

                    let _ = windows::Win32::Foundation::CloseHandle(process_handle);
                    p_name.unwrap_or_else(|| "app.exe".to_string())
                } else {
                    "app.exe".to_string()
                }
            } else {
                "app.exe".to_string()
            };

            Some(ForegroundWindowInfo {
                hwnd: hwnd.0 as isize,
                title,
                process_name,
            })
        }
    }

    pub fn activate_window(hwnd_val: isize) -> bool {
        unsafe {
            let hwnd = HWND(hwnd_val as *mut _);
            if !IsWindow(hwnd).as_bool() {
                return false;
            }

            let foreground_hwnd = GetForegroundWindow();
            if foreground_hwnd == hwnd {
                let _ = SendMessageW(hwnd, WM_CANCELMODE, WPARAM(0), LPARAM(0));
                return true;
            }

            // Cancel any active system/context menu that could trap keystrokes
            if foreground_hwnd.0 != (0 as _) {
                let _ = SendMessageW(foreground_hwnd, WM_CANCELMODE, WPARAM(0), LPARAM(0));
            }
            let _ = SendMessageW(hwnd, WM_CANCELMODE, WPARAM(0), LPARAM(0));

            let mut foreground_pid = 0u32;
            let foreground_thread = GetWindowThreadProcessId(foreground_hwnd, Some(&mut foreground_pid));
            let mut target_pid = 0u32;
            let target_thread = GetWindowThreadProcessId(hwnd, Some(&mut target_pid));
            let current_thread = GetCurrentThreadId();

            // Attempt AttachThreadInput + SetForegroundWindow first without tapping Alt (avoids triggering menu bars in Chromium/Notepad)
            if foreground_thread != 0 && current_thread != foreground_thread {
                let _ = AttachThreadInput(current_thread, foreground_thread, true);
            }
            if target_thread != 0 && current_thread != target_thread {
                let _ = AttachThreadInput(current_thread, target_thread, true);
            }

            let _ = BringWindowToTop(hwnd);
            let mut res = SetForegroundWindow(hwnd);
            let _ = SendMessageW(hwnd, WM_CANCELMODE, WPARAM(0), LPARAM(0));

            if target_thread != 0 && current_thread != target_thread {
                let _ = AttachThreadInput(current_thread, target_thread, false);
            }
            if foreground_thread != 0 && current_thread != foreground_thread {
                let _ = AttachThreadInput(current_thread, foreground_thread, false);
            }

            // Fallback: only if Windows foreground lock still blocked activation, pulse synthetic Alt and retry
            if GetForegroundWindow() != hwnd && !res.as_bool() {
                let alt_tap = [
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VIRTUAL_KEY(0x12), // VK_MENU
                                wScan: 0,
                                dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS(0),
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    },
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VIRTUAL_KEY(0x12),
                                wScan: 0,
                                dwFlags: KEYEVENTF_KEYUP,
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    },
                ];
                SendInput(&alt_tap, std::mem::size_of::<INPUT>() as i32);

                if foreground_thread != 0 && current_thread != foreground_thread {
                    let _ = AttachThreadInput(current_thread, foreground_thread, true);
                }
                if target_thread != 0 && current_thread != target_thread {
                    let _ = AttachThreadInput(current_thread, target_thread, true);
                }

                let _ = BringWindowToTop(hwnd);
                res = SetForegroundWindow(hwnd);
                let _ = SendMessageW(hwnd, WM_CANCELMODE, WPARAM(0), LPARAM(0));

                if target_thread != 0 && current_thread != target_thread {
                    let _ = AttachThreadInput(current_thread, target_thread, false);
                }
                if foreground_thread != 0 && current_thread != foreground_thread {
                    let _ = AttachThreadInput(current_thread, foreground_thread, false);
                }
            }

            sleep(Duration::from_millis(35));
            GetForegroundWindow() == hwnd || res.as_bool()
        }
    }

    pub fn get_clipboard_text() -> Option<String> {
        unsafe {
            if OpenClipboard(HWND(0 as _)).is_err() {
                return None;
            }

            let result = if IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok() {
                let handle = GetClipboardData(CF_UNICODETEXT);
                if let Ok(h_global) = handle {
                    let ptr = GlobalLock(windows::Win32::Foundation::HGLOBAL(h_global.0 as _)) as *const u16;
                    if !ptr.is_null() {
                        let mut len = 0;
                        while *ptr.add(len) != 0 {
                            len += 1;
                        }
                        let slice = std::slice::from_raw_parts(ptr, len);
                        let text = OsString::from_wide(slice).to_string_lossy().into_owned();
                        let _ = GlobalUnlock(windows::Win32::Foundation::HGLOBAL(h_global.0 as _));
                        Some(text)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };

            let _ = CloseClipboard();
            result
        }
    }

    pub fn set_clipboard_text(text: &str) -> bool {
        unsafe {
            let mut opened = false;
            for _ in 0..10 {
                if OpenClipboard(HWND(0 as _)).is_ok() {
                    opened = true;
                    break;
                }
                sleep(Duration::from_millis(10));
            }
            if !opened {
                return false;
            }

            let _ = EmptyClipboard();

            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let size = wide.len() * std::mem::size_of::<u16>();

            let h_global = GlobalAlloc(GMEM_MOVEABLE, size);

            let mut success = false;
            if let Ok(handle) = h_global {
                let ptr = GlobalLock(handle) as *mut u16;
                if !ptr.is_null() {
                    std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                    let _ = GlobalUnlock(handle);
                    if let Ok(res_handle) = SetClipboardData(
                        CF_UNICODETEXT,
                        HANDLE(handle.0 as *mut _),
                    ) {
                        if res_handle.0 != (0 as _) {
                            success = true;
                        }
                    }
                }
            }

            let _ = CloseClipboard();
            success
        }
    }

    pub fn release_all_modifiers() {
        unsafe {
            use windows::Win32::UI::Input::KeyboardAndMouse::{
                VK_LMENU, VK_RMENU, VK_MENU, VK_LCONTROL, VK_RCONTROL, VK_CONTROL,
                VK_LSHIFT, VK_RSHIFT, VK_SHIFT, VK_LWIN, VK_RWIN,
            };

            let modifiers = [
                VK_LMENU, VK_RMENU, VK_MENU,
                VK_LCONTROL, VK_RCONTROL, VK_CONTROL,
                VK_LSHIFT, VK_RSHIFT, VK_SHIFT,
                VK_LWIN, VK_RWIN,
            ];

            let mut inputs = Vec::with_capacity(modifiers.len());
            for vk in modifiers {
                inputs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: vk,
                            wScan: 0,
                            dwFlags: KEYEVENTF_KEYUP,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                });
            }
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            sleep(Duration::from_millis(5));
        }
    }

    pub fn simulate_ctrl_v() -> bool {
        unsafe {
            release_all_modifiers();

            let v_key = VIRTUAL_KEY(0x56); // 'V'
            let ctrl_key = VK_CONTROL;

            let key_down = [
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: ctrl_key,
                            wScan: 0,
                            dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS(0),
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: v_key,
                            wScan: 0,
                            dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS(0),
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                },
            ];
            let down_sent = SendInput(&key_down, std::mem::size_of::<INPUT>() as i32);

            // Give Windows & Chromium/Electron event queue 25ms to register key-down
            sleep(Duration::from_millis(25));

            let key_up = [
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: v_key,
                            wScan: 0,
                            dwFlags: KEYEVENTF_KEYUP,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: ctrl_key,
                            wScan: 0,
                            dwFlags: KEYEVENTF_KEYUP,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                },
            ];
            let up_sent = SendInput(&key_up, std::mem::size_of::<INPUT>() as i32);
            down_sent > 0 && up_sent > 0
        }
    }

    pub fn send_unicode_text(text: &str) -> Result<(), String> {
        unsafe {
            let mut inputs = Vec::new();
            for c in text.chars() {
                if c == '\r' {
                    continue;
                }
                if c == '\n' {
                    // Send Shift+Return to prevent instant form/prompt submission in chat apps (Claude, ChatGPT, Slack, Discord)
                    inputs.push(INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VK_SHIFT,
                                wScan: 0,
                                dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS(0),
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    });
                    inputs.push(INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VK_RETURN,
                                wScan: 0,
                                dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS(0),
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    });
                    inputs.push(INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VK_RETURN,
                                wScan: 0,
                                dwFlags: KEYEVENTF_KEYUP,
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    });
                    inputs.push(INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VK_SHIFT,
                                wScan: 0,
                                dwFlags: KEYEVENTF_KEYUP,
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    });
                    continue;
                }

                let mut buf = [0u16; 2];
                let encoded = c.encode_utf16(&mut buf);
                for &u16_code in encoded.iter() {
                    inputs.push(INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VIRTUAL_KEY(0),
                                wScan: u16_code,
                                dwFlags: KEYEVENTF_UNICODE,
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    });
                    inputs.push(INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VIRTUAL_KEY(0),
                                wScan: u16_code,
                                dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                                time: 0,
                                dwExtraInfo: 0,
                            },
                        },
                    });
                }
            }

            if !inputs.is_empty() {
                // Dispatch inputs in 64-event chunks with tiny yields to protect Chromium/Electron message queues
                for chunk in inputs.chunks(64) {
                    let sent = SendInput(chunk, std::mem::size_of::<INPUT>() as i32);
                    if sent == 0 {
                        release_all_modifiers();
                        return Err("Windows blocked simulated keystrokes (target app may be running as Administrator / elevated).".to_string());
                    }
                    if inputs.len() > 64 {
                        sleep(Duration::from_millis(2));
                    }
                }
            }
            Ok(())
        }
    }

    pub fn is_legacy_console_window(hwnd_val: isize) -> bool {
        unsafe {
            let hwnd = HWND(hwnd_val as *mut _);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 {
                if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let mut proc_buf = [0u16; 260];
                    let mut size = proc_buf.len() as u32;
                    let success = QueryFullProcessImageNameW(
                        handle,
                        PROCESS_NAME_FORMAT(0),
                        windows::core::PWSTR(proc_buf.as_mut_ptr()),
                        &mut size,
                    );
                    let _ = windows::Win32::Foundation::CloseHandle(handle);
                    if success.is_ok() && size > 0 {
                        let full = OsString::from_wide(&proc_buf[..size as usize]).to_string_lossy().to_lowercase();
                        return full.contains("cmd.exe") || full.contains("conhost.exe");
                    }
                }
            }
            false
        }
    }

    pub fn insert_text(target_hwnd: isize, text: &str, use_clipboard: bool, restore_delay_ms: u64) -> Result<(), String> {
        if text.trim().is_empty() {
            return Ok(());
        }

        // Release any held modifier keys from hotkey (Alt, Ctrl, Shift, Win)
        release_all_modifiers();

        if target_hwnd != 0 {
            if unsafe { !IsWindow(HWND(target_hwnd as *mut _)).as_bool() } {
                return Err("Target application window was closed before text could be inserted.".to_string());
            }
            let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
            if fg.0 as isize != target_hwnd {
                let activated = activate_window(target_hwnd);
                if !activated && unsafe { GetForegroundWindow().0 as isize != target_hwnd } {
                    return Err("Could not focus target window (it may be minimized or running as Administrator).".to_string());
                }
                sleep(Duration::from_millis(15));
            }
        }

        // Release modifiers again after window activation just in case
        release_all_modifiers();

        let is_console = is_legacy_console_window(target_hwnd);

        // Win32 native SendInput Unicode dispatch (recommended default, never alters clipboard).
        // When user explicitly selects Clipboard Paste in Settings (and target isn't legacy cmd/conhost), honor Clipboard Paste.
        if !use_clipboard || is_console {
            return send_unicode_text(text);
        }

        // Clipboard Paste with preservation
        let old_clipboard = get_clipboard_text();
        let set_ok = set_clipboard_text(text);
        if set_ok {
            sleep(Duration::from_millis(30));
            let pasted = simulate_ctrl_v();
            // Restore clipboard in background thread after target application (Chromium/Electron) reads it
            let delay = restore_delay_ms.max(350);
            std::thread::spawn(move || {
                sleep(Duration::from_millis(delay));
                if let Some(ref prev) = old_clipboard {
                    set_clipboard_text(prev);
                }
            });
            if !pasted {
                return send_unicode_text(text);
            }
        } else {
            // Seamlessly fall back to direct SendInput Unicode injection
            return send_unicode_text(text);
        }

        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub mod mac_impl {
    use super::ForegroundWindowInfo;
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::thread::sleep;
    use std::time::Duration;

    pub fn get_foreground_window() -> Option<ForegroundWindowInfo> {
        let script = r#"
tell application "System Events"
    set frontProc to first application process whose frontmost is true
    set procName to name of frontProc
    set procId to unix id of frontProc
    set winTitle to ""
    try
        set winTitle to name of front window of frontProc
    end try
    return (procId as text) & "|||" & procName & "|||" & winTitle
end tell
"#;
        let output = Command::new("osascript").arg("-e").arg(script).output().ok()?;
        if !output.status.success() {
            return None;
        }
        let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let parts: Vec<&str> = raw.splitn(3, "|||").collect();
        if parts.len() < 2 {
            return None;
        }
        let pid: isize = parts[0].trim().parse().unwrap_or(0);
        let process_name = parts[1].trim().to_string();
        let title = parts.get(2).map(|s| s.trim().to_string()).unwrap_or_default();
        if pid == 0 && process_name.is_empty() {
            return None;
        }
        Some(ForegroundWindowInfo {
            hwnd: pid,
            title: if title.is_empty() { process_name.clone() } else { title },
            process_name,
        })
    }

    pub fn activate_window(pid: isize) -> bool {
        if pid <= 0 {
            return false;
        }
        let script = format!(
            "tell application \"System Events\" to set frontmost of (first application process whose unix id is {}) to true",
            pid
        );
        let ok = Command::new("osascript")
            .arg("-e")
            .arg(&script)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if ok {
            sleep(Duration::from_millis(45));
        }
        ok
    }

    pub fn get_clipboard_text() -> Option<String> {
        let output = Command::new("pbpaste").output().ok()?;
        if output.status.success() {
            Some(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            None
        }
    }

    pub fn set_clipboard_text(text: &str) -> bool {
        let mut child = match Command::new("pbcopy").stdin(Stdio::piped()).spawn() {
            Ok(c) => c,
            Err(_) => return false,
        };
        if let Some(mut stdin) = child.stdin.take() {
            if stdin.write_all(text.as_bytes()).is_err() {
                drop(stdin);
                let _ = child.wait();
                return false;
            }
        }
        child.wait().map(|s| s.success()).unwrap_or(false)
    }

    pub fn insert_text(
        target_hwnd: isize,
        text: &str,
        _use_clipboard: bool,
        restore_delay_ms: u64,
    ) -> Result<(), String> {
        if text.trim().is_empty() {
            return Ok(());
        }

        if target_hwnd > 0 {
            if let Some(fg) = get_foreground_window() {
                if fg.hwnd != target_hwnd {
                    activate_window(target_hwnd);
                }
            } else {
                activate_window(target_hwnd);
            }
        }

        let old_clipboard = get_clipboard_text();
        if !set_clipboard_text(text) {
            return Err("Failed to set macOS clipboard via pbcopy".to_string());
        }

        sleep(Duration::from_millis(25));

        let paste_out = Command::new("osascript")
            .arg("-e")
            .arg("tell application \"System Events\" to keystroke \"v\" using command down")
            .output()
            .map_err(|e| format!("Failed to run osascript paste: {}", e))?;

        if !paste_out.status.success() {
            let err = String::from_utf8_lossy(&paste_out.stderr).trim().to_string();
            if let Some(prev) = old_clipboard {
                let _ = set_clipboard_text(&prev);
            }
            return Err(format!(
                "macOS text insertion failed (enable Accessibility access for AMIYO FLOW in System Settings -> Privacy & Security -> Accessibility): {}",
                err
            ));
        }

        let delay = restore_delay_ms.max(400);
        std::thread::spawn(move || {
            sleep(Duration::from_millis(delay));
            if let Some(ref prev) = old_clipboard {
                set_clipboard_text(prev);
            }
        });

        Ok(())
    }
}

pub fn get_foreground_window() -> Option<ForegroundWindowInfo> {
    #[cfg(target_os = "windows")]
    {
        win_impl::get_foreground_window()
    }
    #[cfg(target_os = "macos")]
    {
        mac_impl::get_foreground_window()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        None
    }
}

pub fn insert_text(target_hwnd: isize, text: &str, use_clipboard: bool, restore_delay_ms: u64) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win_impl::insert_text(target_hwnd, text, use_clipboard, restore_delay_ms)
    }
    #[cfg(target_os = "macos")]
    {
        mac_impl::insert_text(target_hwnd, text, use_clipboard, restore_delay_ms)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (target_hwnd, text, use_clipboard, restore_delay_ms);
        Err("Text insertion is supported on Windows and macOS".to_string())
    }
}
