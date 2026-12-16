//! 이 Mac 의 시스템 단축키(symbolic hotkey) 끄고 켜기.
//!
//! `PushSymbolicHotKeyMode(kHIHotKeyModeAllDisabled)` 를 부르면 ⌘Tab, ⌘Space, Ctrl+←/→, Ctrl+↑, ⌘⇧3/4,
//! 미션 컨트롤·Spotlight 키 같은 시스템 단축키를 macOS 가 가져가지 않고 이 앱의 창으로 보낸다
//! (그러면 평소 키처럼 원격으로 보낸다). VMware Fusion, 원격 데스크톱 앱들이 쓰는 방법이다.
//!
//! - 이 앱이 맨 앞에 있는 동안만 적용되고, 다른 앱으로 가거나 이 앱이 끝나면 macOS 가 저절로 되돌린다.
//! - 손쉬운 사용 권한이 있어야 실제로 꺼진다. 없으면 macOS 는 요청만 받아 두고 아무것도 끄지 않는다.
//! - 트랙패드 제스처는 시스템 단축키가 아니라서 영향을 받지 않는다.

use std::ffi::c_void;
use std::ptr::NonNull;

#[repr(C)]
struct Opaque([u8; 0]);

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn PushSymbolicHotKeyMode(options: u32) -> *mut c_void;
    fn PopSymbolicHotKeyMode(token: *mut c_void);
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
    static kAXTrustedCheckOptionPrompt: *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: Opaque;
    static kCFTypeDictionaryValueCallBacks: Opaque;
    fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: isize,
        key_callbacks: *const Opaque,
        value_callbacks: *const Opaque,
    ) -> *const c_void;
    fn CFRelease(cf: *const c_void);
}

/// kHIHotKeyModeAllDisabledExceptUniversalAccess: 확대/축소·VoiceOver 같은 손쉬운 사용 단축키는 이 Mac 에 남긴다
const ALL_DISABLED_EXCEPT_UNIVERSAL_ACCESS: u32 = 1 << 1;

/// 이 프로세스(또는 이 프로세스를 띄운 앱)에 손쉬운 사용 권한이 있는지
pub fn accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

/// 손쉬운 사용 권한을 묻는 macOS 창을 띄운다 (권한이 이미 있으면 아무것도 하지 않음)
fn prompt_accessibility() {
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let dict = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        );
        if !dict.is_null() {
            AXIsProcessTrustedWithOptions(dict);
            CFRelease(dict);
        }
    }
}

/// `set` 의 결과
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// 그대로
    None,
    /// 시스템 단축키를 껐다 (원격으로 보냄)
    Disabled,
    /// 끄려 했지만 손쉬운 사용 권한이 없어 이 Mac 이 계속 처리한다
    NoPermission,
    /// 다시 켰다 (이 Mac 이 처리)
    Restored,
}

pub struct SystemHotkeys {
    token: Option<NonNull<c_void>>,
    /// 지금 요청이 손쉬운 사용 권한이 있을 때 넣은 것인지 (없을 때 넣은 요청은 권한이 생겨도 적용되지 않는다)
    trusted: bool,
    prompted: bool,
    /// 이 파일이 있으면 권한을 이미 물어본 것 (연결 창은 연결마다 새로 뜨므로 매번 묻지 않도록)
    asked_marker: Option<std::path::PathBuf>,
}

impl SystemHotkeys {
    pub fn new(asked_marker: Option<std::path::PathBuf>) -> Self {
        let prompted = asked_marker.as_ref().is_some_and(|p| p.exists());
        SystemHotkeys { token: None, trusted: false, prompted, asked_marker }
    }

    /// off = true: 시스템 단축키를 끈다 (이 앱이 받아서 원격으로 보냄). false: 되돌린다.
    /// 권한 없이 켜 둔 상태에서 다시 부르면 권한이 생겼는지 확인하고, 생겼으면 다시 적용한다.
    pub fn set(&mut self, off: bool) -> Change {
        if !off {
            return match self.token.take() {
                Some(t) => {
                    unsafe { PopSymbolicHotKeyMode(t.as_ptr()) };
                    let was = self.trusted;
                    self.trusted = false;
                    if was {
                        Change::Restored
                    } else {
                        Change::None
                    }
                }
                None => Change::None,
            };
        }
        if self.token.is_some() {
            if self.trusted || !accessibility_trusted() {
                return Change::None;
            }
            // 권한이 방금 생겼다: 예전 요청을 빼고 다시 넣어야 적용된다
            self.set(false);
        }
        let trusted = accessibility_trusted();
        if !trusted && !self.prompted {
            self.prompted = true;
            if let Some(p) = &self.asked_marker {
                if let Some(dir) = p.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(p, b"");
            }
            prompt_accessibility();
        }
        let t = unsafe { PushSymbolicHotKeyMode(ALL_DISABLED_EXCEPT_UNIVERSAL_ACCESS) };
        self.token = NonNull::new(t);
        self.trusted = trusted && self.token.is_some();
        if self.trusted {
            Change::Disabled
        } else {
            Change::NoPermission
        }
    }
}

impl Drop for SystemHotkeys {
    fn drop(&mut self) {
        self.set(false);
    }
}
