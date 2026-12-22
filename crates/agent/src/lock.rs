use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};

use endpoint::log;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::{
            GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTHEADER, RID_INPUT, RIM_TYPEKEYBOARD,
        },
        WindowsAndMessaging::{
            DefWindowProcW, WM_INPUT, WM_KEYDOWN, WM_KEYFIRST, WM_KEYLAST, WM_MOUSEFIRST,
            WM_MOUSELAST, WM_SYSKEYDOWN,
        },
    },
};

use crate::{gameinput, keyboard};

const VK_F9: usize = 0x78;
const WM_MOUSEHOVER: u32 = 0x02A1;
pub const WM_MOUSELEAVE: u32 = 0x02A3;

const TAG: isize = 0x6D63_7067 << 32;
const LOW_HALF: isize = 0xFFFF_FFFF;

static LOCKED: AtomicBool = AtomicBool::new(false);
static TAKEOVERS: AtomicU64 = AtomicU64::new(0);

pub fn tag(lparam: LPARAM) -> LPARAM {
    (lparam & LOW_HALF) | TAG
}

pub fn untag(lparam: LPARAM) -> Option<LPARAM> {
    (lparam & !LOW_HALF == TAG).then_some(lparam & LOW_HALF)
}

pub fn locked() -> bool {
    LOCKED.load(Ordering::Acquire)
}

pub fn takeovers() -> u64 {
    TAKEOVERS.load(Ordering::Acquire)
}

pub fn set(locked: bool) {
    if LOCKED.swap(locked, Ordering::AcqRel) != locked {
        log!("input {}", if locked { "locked" } else { "unlocked" });
    }
}

fn take_over() {
    if LOCKED.swap(false, Ordering::AcqRel) {
        TAKEOVERS.fetch_add(1, Ordering::AcqRel);
        keyboard::release_all();
        gameinput::release();
        log!("the player took over with F9");
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Pass,
    Drop,
    TakeOver,
    RawInput,
}

fn classify(message: u32, wparam: WPARAM) -> Verdict {
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN if wparam == VK_F9 => Verdict::TakeOver,
        WM_KEYFIRST..=WM_KEYLAST | WM_MOUSEFIRST..=WM_MOUSELAST | WM_MOUSEHOVER | WM_MOUSELEAVE => {
            Verdict::Drop
        }
        WM_INPUT => Verdict::RawInput,
        _ => Verdict::Pass,
    }
}

fn raw_keyboard(handle: LPARAM) -> Option<bool> {
    // SAFETY: an all-zero RAWINPUT is valid plain data.
    let mut raw: RAWINPUT = unsafe { std::mem::zeroed() };
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: `raw` is writable for `size` bytes; a larger (HID) input fails instead of writing past it.
    let read = unsafe {
        GetRawInputData(
            handle as HRAWINPUT,
            RID_INPUT,
            (&raw mut raw).cast(),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD {
        return None;
    }
    // SAFETY: the header says the union holds keyboard input.
    let keyboard = unsafe { raw.data.keyboard };
    Some(
        usize::from(keyboard.VKey) == VK_F9
            && matches!(keyboard.Message, WM_KEYDOWN | WM_SYSKEYDOWN),
    )
}

pub fn filter(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if !locked() {
        return None;
    }
    match classify(message, wparam) {
        Verdict::Pass => None,
        Verdict::Drop => Some(0),
        Verdict::TakeOver => {
            take_over();
            Some(0)
        }
        Verdict::RawInput => {
            if raw_keyboard(lparam)? {
                take_over();
            }
            Some(unsafe { DefWindowProcW(hwnd, message, wparam, lparam) })
        }
    }
}

pub struct Hidden {
    hidden: [AtomicI64; 4],
    shown: [AtomicI64; 4],
}

pub const MOTION_X: usize = 0;
pub const MOTION_Y: usize = 1;
pub const WHEEL_X: usize = 2;
pub const WHEEL_Y: usize = 3;

impl Hidden {
    const fn new() -> Self {
        Self {
            hidden: [const { AtomicI64::new(0) }; 4],
            shown: [const { AtomicI64::new(0) }; 4],
        }
    }

    pub fn shown(&self, index: usize, real: i64, locked: bool) -> i64 {
        if locked {
            let shown = self.shown[index].load(Ordering::Relaxed);
            self.hidden[index].store(real.wrapping_sub(shown), Ordering::Relaxed);
            shown
        } else {
            let shown = real.wrapping_sub(self.hidden[index].load(Ordering::Relaxed));
            self.shown[index].store(shown, Ordering::Relaxed);
            shown
        }
    }
}

pub static HIDDEN: Hidden = Hidden::new();

#[cfg(test)]
mod tests {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WM_ACTIVATE, WM_CHAR, WM_CLOSE, WM_KEYUP, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL,
        WM_SIZE, WM_SYSKEYUP,
    };

    use super::*;

    #[test]
    fn tags_round_trip_and_real_parameters_are_not_tagged() {
        for lparam in [0, 1, 0x001E_0001, 0xC01E_0001, 0x7FFF_7FFF] {
            assert_eq!(untag(tag(lparam)), Some(lparam));
            assert_eq!(untag(lparam), None);
        }
        assert_eq!(untag(0xC01E_0001_u32 as i32 as isize), None);
    }

    #[test]
    fn real_input_is_dropped_and_window_management_passes() {
        for message in [
            WM_KEYDOWN,
            WM_KEYUP,
            WM_CHAR,
            WM_SYSKEYDOWN,
            WM_SYSKEYUP,
            WM_MOUSEMOVE,
            WM_LBUTTONDOWN,
            WM_MOUSEWHEEL,
            WM_MOUSELEAVE,
        ] {
            assert_eq!(classify(message, 0x41), Verdict::Drop, "{message:#x}");
        }
        for message in [WM_ACTIVATE, WM_SIZE, WM_CLOSE] {
            assert_eq!(classify(message, 0), Verdict::Pass, "{message:#x}");
        }
        assert_eq!(classify(WM_INPUT, 0), Verdict::RawInput);
    }

    #[test]
    fn f9_down_takes_over_and_its_release_is_dropped() {
        assert_eq!(classify(WM_KEYDOWN, VK_F9), Verdict::TakeOver);
        assert_eq!(classify(WM_SYSKEYDOWN, VK_F9), Verdict::TakeOver);
        assert_eq!(classify(WM_KEYUP, VK_F9), Verdict::Drop);
    }

    #[test]
    fn hidden_motion_stops_while_locked_and_resumes_without_a_jump() {
        let hidden = Hidden::new();
        assert_eq!(hidden.shown(MOTION_X, 10, false), 10);
        assert_eq!(hidden.shown(MOTION_X, 30, true), 10);
        assert_eq!(hidden.shown(MOTION_X, 60, true), 10);
        assert_eq!(hidden.shown(MOTION_X, 60, false), 10);
        assert_eq!(hidden.shown(MOTION_X, 65, false), 15);
        assert_eq!(hidden.shown(WHEEL_Y, -120, false), -120);
    }
}
