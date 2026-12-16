//! 시스템 단축키를 어느 Mac 이 처리할지 정한다.
//!
//! - 원격 창이 **전체 화면이고 포커스가 있고 연결되어 있을 때만** ⌘Tab, ⌘Space, Ctrl+←/→, Ctrl+↑, ⌘⇧3/4,
//!   미션 컨트롤 키 같은 시스템 단축키를 이 Mac 이 처리하지 않고 원격 Mac 으로 보낸다.
//! - 그 밖의 경우(창 모드, 다른 앱으로 전환, 다른 Space 로 넘어감, 연결 끊김, 보기 전용)에는 이 Mac 이 처리한다.
//! - 트랙패드 3·4손가락 제스처(Space 전환, 미션 컨트롤, 앱 Exposé)는 시스템 단축키가 아니므로 늘 이 Mac 이 처리하고,
//!   원격으로는 절대 보내지 않는다. 전체 화면의 원격 화면에서 빠져나오는 길이다.

/// 클라이언트 설정 `system_shortcuts`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemShortcuts {
    /// 전체 화면일 때 원격으로 (기본값)
    Fullscreen,
    /// 늘 이 Mac 이 처리
    Off,
}

impl SystemShortcuts {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "never" | "local" | "false" | "no" | "0" => SystemShortcuts::Off,
            _ => SystemShortcuts::Fullscreen,
        }
    }
}

/// 원격 창의 지금 상태
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowState {
    pub connected: bool,
    /// 원격 창이 키 입력을 받는 창인지 (다른 앱으로 가면 false)
    pub focused: bool,
    pub fullscreen: bool,
    /// 창이 보이지 않음 (3·4손가락으로 다른 Space 로 넘어갔을 때 등)
    pub occluded: bool,
    /// --view-only: 키보드를 보내지 않으므로 가로챌 이유가 없다
    pub view_only: bool,
}

/// 시스템 단축키를 원격으로 보낼지
pub fn wanted(setting: SystemShortcuts, s: WindowState) -> bool {
    setting == SystemShortcuts::Fullscreen && s.connected && s.focused && s.fullscreen && !s.occluded && !s.view_only
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_setting() {
        for s in ["fullscreen", "Fullscreen", " fullscreen ", "", "on", "true", "whatever"] {
            assert_eq!(SystemShortcuts::parse(s), SystemShortcuts::Fullscreen, "{s:?}");
        }
        for s in ["off", "OFF", "never", "local", "false", "no", "0"] {
            assert_eq!(SystemShortcuts::parse(s), SystemShortcuts::Off, "{s:?}");
        }
    }

    /// 모든 조합 (설정 2 × 상태 2^5): 전체 화면 + 포커스 + 연결 + 보임 + 조작 가능일 때만 원격으로
    #[test]
    fn only_focused_visible_fullscreen_session_captures() {
        for setting in [SystemShortcuts::Fullscreen, SystemShortcuts::Off] {
            for bits in 0u8..32 {
                let s = WindowState {
                    connected: bits & 1 != 0,
                    focused: bits & 2 != 0,
                    fullscreen: bits & 4 != 0,
                    occluded: bits & 8 != 0,
                    view_only: bits & 16 != 0,
                };
                let expect = setting == SystemShortcuts::Fullscreen && bits == 0b0_0111;
                assert_eq!(wanted(setting, s), expect, "{setting:?} {s:?}");
            }
        }
    }
}
