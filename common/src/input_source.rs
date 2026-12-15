//! macOS 입력 소스(한국어 ↔ ABC) 읽기와 고르기 (Carbon Text Input Sources).
//!
//! 클라이언트 Mac 에서 Caps Lock 으로 입력 소스를 바꾸면 winit 이 그 키를 넘겨주지 않는다.
//! 그래서 클라이언트는 자기 입력 소스가 ASCII(ABC)인지를 보고, 바뀌면 호스트에 알린다.
//! 알림은 기존 `VirtualKey` 메시지에 아래 키 값을 실어 보낸다 (통신 규약은 그대로, 예전 호스트는 무시).

/// 한글 입력으로 (Windows 의 VK_IME_ON)
pub const VK_IME_ON: u16 = 0x16;
/// 영문(ABC) 입력으로 (Windows 의 VK_IME_OFF)
pub const VK_IME_OFF: u16 = 0x1A;

/// 입력 소스가 ASCII 인지(ABC 등)에 맞는 키 값
pub fn vk_for(ascii: bool) -> u16 {
    if ascii {
        VK_IME_OFF
    } else {
        VK_IME_ON
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;

    type CFTypeRef = *const c_void;

    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        static kTISPropertyInputSourceIsASCIICapable: CFTypeRef;
        static kTISPropertyInputSourceIsSelectCapable: CFTypeRef;
        static kTISPropertyInputSourceCategory: CFTypeRef;
        static kTISCategoryKeyboardInputSource: CFTypeRef;
        fn TISCopyCurrentKeyboardInputSource() -> CFTypeRef;
        fn TISCopyCurrentASCIICapableKeyboardInputSource() -> CFTypeRef;
        fn TISCreateInputSourceList(properties: CFTypeRef, include_all_installed: u8) -> CFTypeRef;
        fn TISGetInputSourceProperty(source: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
        fn TISSelectInputSource(source: CFTypeRef) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: CFTypeRef);
        fn CFEqual(a: CFTypeRef, b: CFTypeRef) -> u8;
        fn CFBooleanGetValue(b: CFTypeRef) -> u8;
        fn CFArrayGetCount(a: CFTypeRef) -> isize;
        fn CFArrayGetValueAtIndex(a: CFTypeRef, i: isize) -> CFTypeRef;
    }

    /// CF 객체를 다 쓰면 놓는다
    struct Owned(CFTypeRef);
    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) }
            }
        }
    }

    fn flag(src: CFTypeRef, key: CFTypeRef) -> bool {
        unsafe {
            let v = TISGetInputSourceProperty(src, key);
            !v.is_null() && CFBooleanGetValue(v) != 0
        }
    }

    fn is_ascii(src: CFTypeRef) -> bool {
        flag(src, unsafe { kTISPropertyInputSourceIsASCIICapable })
    }

    /// 지금 입력 소스가 ASCII(ABC 같은 영문 자판)인지. 알 수 없으면 None
    pub fn current_is_ascii() -> Option<bool> {
        let cur = Owned(unsafe { TISCopyCurrentKeyboardInputSource() });
        (!cur.0.is_null()).then(|| is_ascii(cur.0))
    }

    /// 영문(ascii = true) 또는 한글 같은 비영문 입력 소스를 고른다. 이미 그렇다면 그대로.
    /// 비영문은 켜 둔 입력 소스 중 고를 수 있는 첫 번째 (한국어 사용자는 보통 '2벌식' 하나).
    /// 반환: 바꿨으면 true
    pub fn select(ascii: bool) -> bool {
        if current_is_ascii() == Some(ascii) {
            return false;
        }
        unsafe {
            if ascii {
                let abc = Owned(TISCopyCurrentASCIICapableKeyboardInputSource());
                return !abc.0.is_null() && TISSelectInputSource(abc.0) == 0;
            }
            let list = Owned(TISCreateInputSourceList(std::ptr::null(), 0));
            if list.0.is_null() {
                return false;
            }
            for i in 0..CFArrayGetCount(list.0) {
                let s = CFArrayGetValueAtIndex(list.0, i);
                let cat = TISGetInputSourceProperty(s, kTISPropertyInputSourceCategory);
                let keyboard = !cat.is_null() && CFEqual(cat, kTISCategoryKeyboardInputSource) != 0;
                if keyboard && flag(s, kTISPropertyInputSourceIsSelectCapable) && !is_ascii(s) {
                    return TISSelectInputSource(s) == 0;
                }
            }
            false
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::{current_is_ascii, select};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_values() {
        assert_eq!(vk_for(true), VK_IME_OFF);
        assert_eq!(vk_for(false), VK_IME_ON);
        // 클라이언트의 한/영(0x15)·한자(0x19) 와 겹치지 않음
        assert!(![0x15, 0x19].contains(&VK_IME_ON) && ![0x15, 0x19].contains(&VK_IME_OFF));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reads_current_input_source() {
        // 입력 소스는 바꾸지 않고 읽기만 (화면에 영향 없음)
        assert!(current_is_ascii().is_some());
    }
}
