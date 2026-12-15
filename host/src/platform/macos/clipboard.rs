//! macOS 클립보드(NSPasteboard) 텍스트 동기화. 변경 카운터를 150ms 마다 확인한다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use objc2::msg_send;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_foundation::NSString;

use miles_common::proto::{to_unix_newlines, HostMsg, MAX_CLIPBOARD_BYTES};

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSPasteboardTypeString: &'static NSString;
}

fn general_pasteboard() -> Option<Retained<AnyObject>> {
    let cls = AnyClass::get(c"NSPasteboard")?;
    unsafe { msg_send![cls, generalPasteboard] }
}

fn change_count() -> isize {
    autoreleasepool(|_| match general_pasteboard() {
        Some(pb) => unsafe { msg_send![&pb, changeCount] },
        None => -1,
    })
}

/// 비밀번호 관리자가 '숨김'으로 표시한 클립보드 항목 (nspasteboard.org 규약: 1Password, Bitwarden, 암호 앱 등)
const CONCEALED_TYPE: &str = "org.nspasteboard.ConcealedType";

/// 클립보드에 이 형식이 들어 있는지
fn has_type(pb: &AnyObject, ty: &str) -> bool {
    let types: Option<Retained<AnyObject>> = unsafe { msg_send![pb, types] };
    let ty = NSString::from_str(ty);
    types.is_some_and(|t| unsafe {
        let b: Bool = msg_send![&t, containsObject: &*ty];
        b.as_bool()
    })
}

/// 클라이언트로 보낼 텍스트. 숨김 항목(비밀번호 등)은 보내지 않는다 (클라이언트 → 호스트 방향과 같은 규칙)
fn shareable_text(pb: &AnyObject) -> Option<String> {
    if has_type(pb, CONCEALED_TYPE) {
        miles_common::log!("클립보드: 비밀번호 관리자의 숨김 항목이라 원격 기기로 보내지 않습니다");
        return None;
    }
    let s: Option<Retained<NSString>> = unsafe { msg_send![pb, stringForType: NSPasteboardTypeString] };
    s.map(|s| s.to_string())
}

fn get_text() -> Option<String> {
    autoreleasepool(|_| general_pasteboard().and_then(|pb| shareable_text(&pb)))
}

/// 텍스트를 넣고 넣은 뒤의 변경 카운터를 반환
fn set_text(text: &str) -> Option<isize> {
    autoreleasepool(|_| {
        let pb = general_pasteboard()?;
        let ns = NSString::from_str(text);
        unsafe {
            let _: isize = msg_send![&pb, clearContents];
            let ok: Bool = msg_send![&pb, setString: &*ns, forType: NSPasteboardTypeString];
            if !ok.as_bool() {
                return None;
            }
            Some(msg_send![&pb, changeCount])
        }
    })
}

/// 클립보드 감시 스레드.
/// - 호스트(Mac)에서 복사하면 `out` 으로 클라이언트에 전송
/// - `incoming` 으로 받은 텍스트를 Mac 클립보드에 설정
pub fn run(out: Sender<Vec<u8>>, incoming: Receiver<String>, stop: Arc<AtomicBool>) {
    let mut last_count = change_count();
    let mut last_text: Option<String> = None;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(150));
        while let Ok(text) = incoming.try_recv() {
            if last_text.as_deref() == Some(text.as_str()) {
                continue;
            }
            if let Some(c) = set_text(&to_unix_newlines(&text)) {
                last_count = c;
                last_text = Some(text);
            }
        }
        let c = change_count();
        if c != last_count {
            last_count = c;
            if let Some(t) = get_text() {
                let t = to_unix_newlines(&t);
                if !t.is_empty() && t.len() <= MAX_CLIPBOARD_BYTES && last_text.as_deref() != Some(t.as_str()) {
                    let _ = out.send(HostMsg::Clipboard { text: t.clone() }.encode());
                    last_text = Some(t);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시험용 클립보드 (사용자의 실제 클립보드는 건드리지 않는다)
    fn scratch_pasteboard() -> Retained<AnyObject> {
        let cls = AnyClass::get(c"NSPasteboard").unwrap();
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
    fn concealed_items_stay_on_the_host() {
        autoreleasepool(|_| {
            let pb = scratch_pasteboard();
            put(&pb, "평범한 글", None);
            assert_eq!(shareable_text(&pb).as_deref(), Some("평범한 글"));
            put(&pb, "hunter2", Some(CONCEALED_TYPE));
            assert_eq!(shareable_text(&pb), None, "비밀번호 관리자 항목은 보내지 않음");
            put(&pb, "임시", Some("org.nspasteboard.TransientType"));
            assert_eq!(shareable_text(&pb).as_deref(), Some("임시"));
            unsafe {
                let _: () = msg_send![&pb, releaseGlobally];
            }
        });
    }
}
