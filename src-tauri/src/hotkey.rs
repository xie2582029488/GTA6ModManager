//! A system-wide hotkey that brings GTA6 Mod Manager back in front, also from the tray.
//!
//! One dedicated thread holds the registration and waits for WM_HOTKEY; replacing the hotkey posts
//! WM_QUIT to that thread and starts a new one, so no message queue of the main thread is touched.

use std::sync::Mutex;

use anyhow::{Result, bail, ensure};

/// The hotkey the settings hold until the user picks another.
pub const DEFAULT: &str = "Ctrl+Alt+G";

/// The choices the settings page offers.
pub const CHOICES: [&str; 5] = [DEFAULT, "Ctrl+Shift+G", "Ctrl+Alt+M", "Alt+F9", "F9"];

const MOD_ALT: u32 = 0x0001;
const MOD_CONTROL: u32 = 0x0002;
const MOD_SHIFT: u32 = 0x0004;
const MOD_WIN: u32 = 0x0008;
const MOD_NOREPEAT: u32 = 0x4000;
const HOTKEY_ID: i32 = 0x6d31;

/// The thread that holds the hotkey now, with the spec it was started for.
static ACTIVE: Mutex<Option<(u32, String)>> = Mutex::new(None);

/// Is this "off" rather than a key combination?
pub fn off(spec: &str) -> bool {
    let s = spec.trim().to_ascii_lowercase();
    s.is_empty() || ["off", "none", "关闭", "aus", "无"].contains(&s.as_str())
}

/// `Ctrl+Alt+G` or `F9` into the Windows modifier bits and virtual-key code.
pub fn parse(spec: &str) -> Result<(u32, u32)> {
    let parts: Vec<&str> = spec.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
    ensure!(!parts.is_empty(), "The hotkey is empty");
    let mut mods = MOD_NOREPEAT;
    let mut vk: Option<u32> = None;
    for part in &parts {
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" | "strg" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" | "umschalt" => mods |= MOD_SHIFT,
            "win" | "super" | "cmd" | "meta" => mods |= MOD_WIN,
            _ => {
                ensure!(vk.is_none(), "Only one key may follow the modifiers in {spec}");
                vk = Some(virtual_key(part).ok_or_else(|| anyhow::anyhow!("Unknown key {part} in {spec}"))?);
            }
        }
    }
    let vk = vk.ok_or_else(|| anyhow::anyhow!("The hotkey needs a key, such as G or F9"))?;
    // A plain letter or F key alone would steal that key from every program.
    ensure!(mods != MOD_NOREPEAT || vk >= 0x70, "A hotkey without Ctrl or Alt needs a function key such as F9");
    Ok((mods, vk))
}

/// A key name as written in the settings to a Windows virtual-key code.
pub fn virtual_key(name: &str) -> Option<u32> {
    let n = name.trim();
    let upper = n.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix('F').and_then(|r| r.parse::<u32>().ok()) {
        if (1..=24).contains(&rest) {
            return Some(0x70 + rest - 1);
        }
    }
    if upper.len() == 1 {
        let c = upper.chars().next()?;
        if c.is_ascii_alphabetic() || c.is_ascii_digit() {
            return Some(c as u32);
        }
    }
    match upper.as_str() {
        "SPACE" => Some(0x20),
        "TAB" => Some(0x09),
        "INSERT" | "INS" => Some(0x2D),
        "DELETE" | "DEL" => Some(0x2E),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PAGEUP" | "PGUP" => Some(0x21),
        "PAGEDOWN" | "PGDN" => Some(0x22),
        _ => None,
    }
}

/// The complement keys of a spec for the settings dropdown: the key without its modifiers plus Ctrl+Alt.
pub fn choices() -> Vec<&'static str> {
    CHOICES.to_vec()
}

/// Register `spec` as the hotkey, replacing the one registered before, and call `then` on every press.
/// With an empty spec or "off" the hotkey is only removed.
pub fn apply<F: Fn() + Send + 'static>(spec: &str, then: F) -> Result<String> {
    stop();
    if off(spec) {
        return Ok(String::new());
    }
    let (mods, vk) = parse(spec)?;
    #[cfg(windows)]
    {
        use std::sync::mpsc;
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::RegisterHotKey;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, PeekMessageW, WM_HOTKEY, PM_NOREMOVE};

        let (ready, wait) = mpsc::channel::<std::result::Result<u32, String>>();
        let wanted = spec.trim().to_string();
        let spec_for_thread = wanted.clone();
        std::thread::Builder::new()
            .name("hotkey".into())
            .spawn(move || unsafe {
                // Make sure this thread has a message queue before the key is registered into it.
                let mut msg: MSG = std::mem::zeroed();
                PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                let ok = RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID, mods, vk);
                if ok == 0 {
                    let _ = ready.send(Err(format!("Windows refused the hotkey {} — another program may use it already", spec_for_thread)));
                    return;
                }
                let tid = GetCurrentThreadId();
                *ACTIVE.lock().unwrap() = Some((tid, spec_for_thread));
                let _ = ready.send(Ok(tid));
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY && msg.wParam == HOTKEY_ID as usize {
                        then();
                    }
                }
                // Unregisters the key of this thread; the id is freed with the thread anyway.
            })
            .map_err(|e| anyhow::anyhow!("The hotkey thread could not start: {e}"))?;
        match wait.recv_timeout(std::time::Duration::from_secs(3)) {
            Ok(Ok(_)) => Ok(wanted),
            Ok(Err(e)) => bail!("{e}"),
            Err(_) => bail!("The hotkey did not confirm in time"),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (vk, then);
        Ok(spec.trim().to_string())
    }
}

/// Remove the hotkey if one is registered.
pub fn stop() {
    let taken = ACTIVE.lock().unwrap().take();
    if let Some((tid, _)) = taken {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
            PostThreadMessageW(tid, WM_QUIT, 0, 0);
        }
        let _ = tid;
    }
}

/// The hotkey that is active right now, in the spelling of the settings; None when off.
pub fn current() -> Option<String> {
    ACTIVE.lock().unwrap().as_ref().map(|(_, s)| s.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_become_modifiers_and_a_key_code() {
        assert_eq!(parse("Ctrl+Alt+G").unwrap(), (MOD_NOREPEAT | MOD_CONTROL | MOD_ALT, 0x47));
        assert_eq!(parse("ctrl + shift + g").unwrap(), (MOD_NOREPEAT | MOD_CONTROL | MOD_SHIFT, 0x47));
        assert_eq!(parse("F9").unwrap(), (MOD_NOREPEAT, 0x78));
        assert_eq!(parse("Alt+F1").unwrap(), (MOD_NOREPEAT | MOD_ALT, 0x70));
        assert_eq!(parse("Ctrl+Alt+M").unwrap(), (MOD_NOREPEAT | MOD_CONTROL | MOD_ALT, 0x4D));
    }

    #[test]
    fn bad_specs_are_refused() {
        for bad in ["", "Hello", "Ctrl+Alt", "Ctrl+Alt+", "Ctrl+Alt+NotAKey", "G", "Ctrl+Escape"] {
            assert!(parse(bad).is_err(), "{bad} should not parse");
        }
    }

    #[test]
    fn off_spellings_are_recognised() {
        for s in ["", "  ", "off", "OFF", "none", "关闭", "aus"] {
            assert!(off(s), "{s:?} is off");
        }
        assert!(!off("Ctrl+Alt+G"));
        assert!(!off("F9"));
    }

    #[test]
    fn every_choice_parses() {
        for c in choices() {
            assert!(parse(c).is_ok(), "{c} should parse");
        }
    }
}
