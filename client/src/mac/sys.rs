//! macOS 시스템 기능: 클립보드(NSPasteboard), Caps Lock 상태, App Nap 방지.

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::msg_send;
use objc2_foundation::NSString;

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSPasteboardTypeString: &'static NSString;
}

fn class(name: &std::ffi::CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
}

fn general_pasteboard() -> Option<Retained<AnyObject>> {
    let cls = class(c"NSPasteboard")?;
    unsafe { msg_send![cls, generalPasteboard] }
}

/// 클립보드 변경 카운터 (내용이 바뀔 때마다 증가).
pub fn pasteboard_change_count() -> isize {
    autoreleasepool(|_| match general_pasteboard() {
        Some(pb) => unsafe { msg_send![&pb, changeCount] },
        None => -1,
    })
}

/// 비밀번호 관리자가 '숨김'으로 표시한 클립보드 항목 (nspasteboard.org 규약: 1Password, Bitwarden 등이 쓴다)
pub const CONCEALED_TYPE: &str = "org.nspasteboard.ConcealedType";

/// 클립보드에 이 형식이 들어 있는지
fn has_type(pb: &AnyObject, ty: &str) -> bool {
    let types: Option<Retained<AnyObject>> = unsafe { msg_send![pb, types] };
    let ty = NSString::from_str(ty);
    types.is_some_and(|t| unsafe {
        let b: Bool = msg_send![&t, containsObject: &*ty];
        b.as_bool()
    })
}

/// 원격으로 보낼 텍스트. 숨김 항목(비밀번호 등)은 보내지 않는다
fn shareable_text(pb: &AnyObject) -> Option<String> {
    if has_type(pb, CONCEALED_TYPE) {
        miles_common::log!("클립보드: 비밀번호 관리자의 숨김 항목이라 원격으로 보내지 않습니다");
        return None;
    }
    let s: Option<Retained<NSString>> = unsafe { msg_send![pb, stringForType: NSPasteboardTypeString] };
    s.map(|s| s.to_string())
}

pub fn pasteboard_text() -> Option<String> {
    autoreleasepool(|_| general_pasteboard().and_then(|pb| shareable_text(&pb)))
}

/// 텍스트를 클립보드에 넣고, 넣은 뒤의 변경 카운터를 반환.
pub fn set_pasteboard_text(text: &str) -> isize {
    autoreleasepool(|_| {
        let Some(pb) = general_pasteboard() else { return -1 };
        let ns = NSString::from_str(text);
        unsafe {
            let _: isize = msg_send![&pb, clearContents];
            let _: Bool = msg_send![&pb, setString: &*ns, forType: NSPasteboardTypeString];
            msg_send![&pb, changeCount]
        }
    })
}

/// 현재 Caps Lock 이 켜져 있는지 (NSEventModifierFlagCapsLock = 1 << 16).
pub fn caps_lock_on() -> bool {
    let Some(cls) = class(c"NSEvent") else { return false };
    let flags: usize = unsafe { msg_send![cls, modifierFlags] };
    flags & (1 << 16) != 0
}

/// App Nap / 타이머 지연으로 인한 반응성 저하를 막는다. 반환된 토큰을 살려두는 동안 유지.
pub fn begin_latency_critical_activity() -> Option<Retained<AnyObject>> {
    autoreleasepool(|_| {
        let cls = class(c"NSProcessInfo")?;
        let info: Option<Retained<AnyObject>> = unsafe { msg_send![cls, processInfo] };
        let info = info?;
        // NSActivityUserInitiatedAllowingIdleSystemSleep | NSActivityLatencyCritical
        let options: u64 = (0x00FF_FFFF & !(1u64 << 20)) | 0xFF_0000_0000;
        let reason = NSString::from_str("Miles Desktop 원격 세션");
        unsafe { msg_send![&info, beginActivityWithOptions: options, reason: &*reason] }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시험용 클립보드 (사용자의 실제 클립보드는 건드리지 않는다)
    fn scratch_pasteboard() -> Retained<AnyObject> {
        let cls = class(c"NSPasteboard").unwrap();
        let pb: Option<Retained<AnyObject>> = unsafe { msg_send![cls, pasteboardWithUniqueName] };
        pb.unwrap()
    }

    fn put(pb: &AnyObject, text: &str, extra_type: Option<&str>) {
        let ns = NSString::from_str(text);
        unsafe {
            let _: isize = msg_send![pb, clearContents];
            let _: Bool = msg_send![pb, setString: &*ns, forType: NSPasteboardTypeString];
            if let Some(t) = extra_type {
                let t = NSString::from_str(t);
                let empty = NSString::from_str("");
                let _: Bool = msg_send![pb, setString: &*empty, forType: &*t];
            }
        }
    }

    #[test]
    fn concealed_items_are_not_shared() {
        autoreleasepool(|_| {
            let pb = scratch_pasteboard();
            put(&pb, "평범한 글", None);
            assert_eq!(shareable_text(&pb).as_deref(), Some("평범한 글"));
            put(&pb, "hunter2", Some(CONCEALED_TYPE));
            assert_eq!(shareable_text(&pb), None, "비밀번호 관리자 항목은 보내지 않음");
            // 다른 표시(예: 일시적 항목)는 그대로 보낸다
            put(&pb, "임시", Some("org.nspasteboard.TransientType"));
            assert_eq!(shareable_text(&pb).as_deref(), Some("임시"));
            unsafe {
                let _: () = msg_send![&pb, releaseGlobally];
            }
        });
    }
}
