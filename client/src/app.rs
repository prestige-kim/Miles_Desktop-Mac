//! 창 + 입력 처리 (winit).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{KeyCode, ModifiersState, NativeKeyCode, PhysicalKey};
use winit::window::{CursorIcon, CustomCursor, Fullscreen, Window, WindowId};

use miles_common::log;
use miles_common::proto::{button, ClientMsg};

use crate::capture::{self, SystemShortcuts, WindowState};
use crate::keymap::{map_key, map_native, KeyOptions, Mapped};
use crate::net::{self, NetEvent, NetHandle, VideoSink};

#[derive(Clone, Debug)]
pub struct ClientOptions {
    pub host: String,
    pub key: String,
    pub keys: KeyOptions,
    pub scroll_speed: f64,
    pub clipboard: bool,
    /// 내 Mac 의 입력 소스(한국어/ABC)를 원격 Mac 도 따라가게 한다 (Caps Lock 한/영 전환용)
    pub sync_input_source: bool,
    pub view_only: bool,
    #[allow(dead_code)]
    pub soft: bool,
    pub fullscreen: bool,
    /// 시스템 단축키(⌘Tab, ⌘Space …)를 전체 화면일 때 원격으로 보낼지 (capture.rs)
    pub system_shortcuts: SystemShortcuts,
    /// 연결 전 창 제목에 쓸 기기 이름 (대시보드가 넘겨줌)
    pub name: String,
    /// 다시 시도해도 소용없는 오류(접속 키 불일치 등)면 "FATAL: 이유" 를 출력하고 종료 (대시보드가 이유를 표시)
    pub exit_on_fatal: bool,
    /// 5초마다 수신 프레임 수/지연을 터미널에 출력
    pub stats: bool,
    /// 설정이 없어서 연결할 수 없을 때 창 제목에 보여줄 안내
    pub config_error: Option<String>,
    /// 상태 폴더 (이 기기가 원격 제어되는 중인지 확인: common::presence)
    pub state_dir: std::path::PathBuf,
}

enum Renderer {
    #[cfg(target_os = "macos")]
    Vt(crate::mac::vt::VtRenderer),
    #[cfg(feature = "soft-decode")]
    Soft(crate::soft::SoftRenderer),
}

pub struct App {
    opts: ClientOptions,
    proxy: EventLoopProxy<NetEvent>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    net: Option<NetHandle>,

    // 원격 화면
    frame: Option<(u32, u32)>,
    sized_once: bool,
    host_name: String,
    monitor: (u8, u8),
    status: String,
    rtt: Option<f64>,
    connected: bool,
    last_title: String,
    /// 대시보드가 읽는 상태 로그: 같은 내용을 반복해서 쓰지 않도록
    last_logged: String,
    last_key_request: Instant,
    frames: u64,
    stats_at: Instant,
    stats_frames: u64,

    // 입력
    mods: ModifiersState,
    focused: bool,
    /// 창이 보이지 않음 (다른 Space 로 넘어감 등)
    occluded: bool,
    /// 시스템 단축키를 원격으로 보내려 했지만 손쉬운 사용 권한이 없음 (창 제목에 안내)
    shortcuts_need_permission: bool,
    /// 지금 시스템 단축키를 원격으로 보내는 중인지 (capture::wanted)
    capturing: bool,
    /// 같은 줄을 연결 창마다 한 번만 기록 (대시보드는 로그 끝 4KB 만 읽는다)
    capture_logged: bool,
    no_permission_logged: bool,
    #[cfg(target_os = "macos")]
    hotkeys: crate::mac::hotkeys::SystemHotkeys,
    pending_win: Option<u16>,
    win_down: Option<u16>,
    swallowed: HashSet<KeyCode>,
    scroll_acc: (f64, f64),
    last_mouse: Option<(u16, u16)>,

    // 커서
    cursors: HashMap<u32, CustomCursor>,
    host_cursor_visible: bool,

    // 클립보드 / Caps Lock (macOS, Windows)
    #[allow(dead_code)]
    clip_change: isize,
    #[allow(dead_code)]
    clip_last_text: Option<String>,
    #[allow(dead_code)]
    caps: Option<bool>,
    /// 원격에 마지막으로 알린 내 입력 소스가 ASCII(ABC)인지
    ascii: Option<bool>,
    next_poll: Instant,
    #[cfg(target_os = "macos")]
    _activity: Option<objc2::rc::Retained<objc2::runtime::AnyObject>>,
}

impl App {
    pub fn new(opts: ClientOptions, proxy: EventLoopProxy<NetEvent>) -> Self {
        let name = opts.name.clone();
        #[cfg(target_os = "macos")]
        let asked_marker = opts.state_dir.join("accessibility-asked");
        App {
            opts,
            proxy,
            window: None,
            renderer: None,
            net: None,
            frame: None,
            sized_once: false,
            host_name: name,
            monitor: (0, 1),
            status: crate::i18n::starting(),
            rtt: None,
            connected: false,
            last_title: String::new(),
            last_logged: String::new(),
            last_key_request: Instant::now() - Duration::from_secs(5),
            frames: 0,
            stats_at: Instant::now(),
            stats_frames: 0,
            mods: ModifiersState::empty(),
            focused: false,
            occluded: false,
            shortcuts_need_permission: false,
            capturing: false,
            capture_logged: false,
            no_permission_logged: false,
            #[cfg(target_os = "macos")]
            hotkeys: crate::mac::hotkeys::SystemHotkeys::new(Some(asked_marker)),
            pending_win: None,
            win_down: None,
            swallowed: HashSet::new(),
            scroll_acc: (0.0, 0.0),
            last_mouse: None,
            cursors: HashMap::new(),
            host_cursor_visible: true,
            clip_change: -1,
            clip_last_text: None,
            caps: None,
            ascii: None,
            next_poll: Instant::now(),
            #[cfg(target_os = "macos")]
            _activity: None,
        }
    }

    /// 상태 한 줄을 로그로 (같은 줄 반복은 생략)
    fn log_state(&mut self, line: String) {
        if line != self.last_logged {
            log!("{line}");
            self.last_logged = line;
        }
    }

    fn send(&self, msg: ClientMsg) {
        if let Some(n) = &self.net {
            n.send(&msg);
        }
    }

    fn send_input(&self, msg: ClientMsg) {
        if !self.opts.view_only && self.connected {
            self.send(msg);
        }
    }

    fn update_title(&mut self) {
        let Some(w) = &self.window else { return };
        let title = if self.connected {
            let mut t = format!("Miles Desktop — {}", self.host_name);
            if let Some((fw, fh)) = self.frame {
                t.push_str(&format!(" · {fw}×{fh}"));
            }
            if self.monitor.1 > 1 {
                t.push_str(&format!(" · {}", crate::i18n::monitor(self.monitor.0 + 1, self.monitor.1)));
            }
            if let Some(r) = self.rtt {
                t.push_str(&format!(" · {r:.0}ms"));
            }
            if !self.status.is_empty() {
                t.push_str(&format!(" · {}", self.status));
            }
            if self.shortcuts_need_permission {
                t.push_str(&format!(" · {}", crate::i18n::shortcuts_need_permission()));
            }
            t
        } else if !self.host_name.is_empty() {
            format!("Miles Desktop — {} · {}", self.host_name, self.status)
        } else {
            format!("Miles Desktop — {}", self.status)
        };
        if title != self.last_title {
            w.set_title(&title);
            self.last_title = title;
        }
    }

    fn request_keyframe(&mut self) {
        if self.last_key_request.elapsed() > Duration::from_millis(500) {
            self.last_key_request = Instant::now();
            self.send(ClientMsg::RequestKeyframe);
        }
    }

    /// 창 좌표(물리 픽셀) → 원격 프레임 좌표. 화면 비율 유지(레터박스) 계산은 렌더러와 동일.
    fn to_frame(&self, pos: PhysicalPosition<f64>) -> Option<(u16, u16)> {
        let (fw, fh) = self.frame?;
        let size = self.window.as_ref()?.inner_size();
        if size.width == 0 || size.height == 0 {
            return None;
        }
        let (fw, fh) = (fw as f64, fh as f64);
        let scale = (size.width as f64 / fw).min(size.height as f64 / fh);
        let ox = (size.width as f64 - fw * scale) / 2.0;
        let oy = (size.height as f64 - fh * scale) / 2.0;
        let x = ((pos.x - ox) / scale).clamp(0.0, fw - 1.0);
        let y = ((pos.y - oy) / scale).clamp(0.0, fh - 1.0);
        Some((x as u16, y as u16))
    }

    /// 시스템 단축키를 원격으로 보낼지 다시 정한다 (전체 화면·포커스·연결·보임 상태가 바뀔 때, 그리고 0.3초마다).
    /// 트랙패드 제스처는 여기와 상관없이 늘 이 Mac 이 처리한다.
    fn update_capture(&mut self) {
        let state = WindowState {
            connected: self.connected,
            focused: self.focused,
            fullscreen: self.window.as_ref().is_some_and(|w| w.fullscreen().is_some()),
            occluded: self.occluded,
            view_only: self.opts.view_only,
        };
        let want = capture::wanted(self.opts.system_shortcuts, state);
        self.capturing = want;
        #[cfg(target_os = "macos")]
        {
            use crate::mac::hotkeys::Change;
            let before = self.shortcuts_need_permission;
            match self.hotkeys.set(want) {
                Change::Disabled => {
                    self.shortcuts_need_permission = false;
                    if !self.capture_logged {
                        self.capture_logged = true;
                        log!("시스템 단축키: 전체 화면일 때 원격 Mac 으로 보냄");
                    }
                }
                Change::NoPermission => {
                    self.shortcuts_need_permission = true;
                    if !self.no_permission_logged {
                        self.no_permission_logged = true;
                        log!("시스템 단축키: 손쉬운 사용 권한이 없어 이 Mac 이 처리합니다 (시스템 설정 → 개인정보 보호 및 보안 → 손쉬운 사용 → Miles Desktop)");
                    }
                }
                Change::Restored | Change::None => {}
            }
            if !want {
                self.shortcuts_need_permission = false;
            }
            if before != self.shortcuts_need_permission {
                self.update_title();
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = want;
    }

    fn release_everything(&mut self) {
        self.pending_win = None;
        self.win_down = None;
        self.swallowed.clear();
        self.send_input(ClientMsg::ReleaseAll);
    }

    /// 보류 중인 Windows 키를 실제로 누른다 (다른 키와 조합될 때).
    fn flush_pending_win(&mut self) {
        if let Some(sc) = self.pending_win.take() {
            self.win_down = Some(sc);
            self.send_input(ClientMsg::Key { scancode: sc, extended: true, down: true });
        }
    }

    fn handle_hotkey(&mut self, code: KeyCode, el: &ActiveEventLoop) -> bool {
        let m = self.mods;
        if !(m.control_key() && m.alt_key() && m.super_key()) {
            return false;
        }
        self.run_hotkey(code, el)
    }

    /// 단축키 (Control+Option+Command 또는 Ctrl+Alt+Win 과 함께): F 전체 화면, M 다음 모니터, Q 종료
    fn run_hotkey(&mut self, code: KeyCode, el: &ActiveEventLoop) -> bool {
        match code {
            KeyCode::KeyF => {
                if let Some(w) = &self.window {
                    let fs = w.fullscreen().is_some();
                    w.set_fullscreen(if fs { None } else { Some(Fullscreen::Borderless(None)) });
                }
            }
            KeyCode::KeyM => self.send(ClientMsg::NextMonitor),
            KeyCode::KeyQ => {
                self.release_everything();
                el.exit();
            }
            _ => return false,
        }
        // 단축키에 쓴 Windows 키는 원격으로 보내지 않는다
        self.pending_win = None;
        true
    }

    fn on_key(&mut self, code: KeyCode, pressed: bool, repeat: bool, el: &ActiveEventLoop) {
        // 이 창이 가져간 키(단축키, Ctrl+Space)를 누르고 있으면 오는 되풀이도 원격으로 보내지 않는다
        // (보내면 떼는 것은 가져가 버려서 원격에서 키가 눌린 채 남는다)
        if pressed && repeat && self.swallowed.contains(&code) {
            return;
        }
        if pressed && !repeat && self.handle_hotkey(code, el) {
            self.swallowed.insert(code);
            return;
        }
        if !pressed && self.swallowed.remove(&code) {
            return;
        }
        // 전체 화면에서는 Ctrl+Space(입력 소스 전환)도 이 창으로 온다: 원격만 바꾸면 내 Mac 과 어긋나므로
        // 내 Mac 의 입력 소스를 바꾸고 원격은 따라오게 한다 (Caps Lock 으로 바꿀 때와 같게)
        // (Space 를 먼저 누르고 있다가 Ctrl 을 누른 경우의 되풀이는 이미 원격에 눌린 Space 이므로 그대로 보낸다)
        if pressed
            && !repeat
            && code == KeyCode::Space
            && self.capturing
            && self.opts.sync_input_source
            && self.mods.control_key()
            && !self.mods.super_key()
            && !self.mods.alt_key()
        {
            self.swallowed.insert(code);
            self.toggle_input_source();
            return;
        }
        #[cfg(target_os = "macos")]
        if pressed {
            self.sync_caps_lock();
        }
        self.apply_key(map_key(code, &self.opts.keys), pressed, repeat);
    }

    fn apply_key(&mut self, mapped: Mapped, pressed: bool, repeat: bool) {
        match mapped {
            Mapped::Ignore => {}
            Mapped::LazyWin(sc) => {
                if pressed {
                    if self.win_down.is_none() && !repeat {
                        self.pending_win = Some(sc);
                    }
                } else {
                    // ⌘ 단독 입력은 무시 (다른 키와 함께 눌릴 때만 원격으로 보낸다)
                    if self.pending_win == Some(sc) {
                        self.pending_win = None;
                    }
                    if self.win_down == Some(sc) {
                        self.win_down = None;
                        self.send_input(ClientMsg::Key { scancode: sc, extended: true, down: false });
                    }
                }
            }
            Mapped::Scan(scancode, extended) => {
                if pressed {
                    self.flush_pending_win();
                }
                self.send_input(ClientMsg::Key { scancode, extended, down: pressed });
            }
            Mapped::Vk(vk) => {
                if pressed {
                    self.flush_pending_win();
                }
                self.send_input(ClientMsg::VirtualKey { vk, down: pressed });
            }
            Mapped::InputSource => {
                if pressed && !repeat {
                    self.toggle_input_source();
                }
            }
        }
    }

    /// 입력 소스 바꾸기 (🌐 키, 전체 화면의 Ctrl+Space). 따라가기가 켜져 있으면 내 Mac 을 바꾸고 원격이 따라오게,
    /// 꺼져 있으면 원격만 바꾼다 (오른쪽 ⌘ 와 같음)
    fn toggle_input_source(&mut self) {
        #[cfg(target_os = "macos")]
        if self.opts.sync_input_source {
            if let Some(ascii) = miles_common::input_source::current_is_ascii() {
                miles_common::input_source::select(!ascii);
                self.sync_caps_lock();
                return;
            }
        }
        self.flush_pending_win();
        self.send_input(ClientMsg::VirtualKey { vk: crate::keymap::VK_HANGUL, down: true });
        self.send_input(ClientMsg::VirtualKey { vk: crate::keymap::VK_HANGUL, down: false });
    }

    /// 원격 Caps Lock 과 입력 소스를 내 컴퓨터 상태와 맞춘다.
    /// 맥: winit 이 Caps Lock 을 키 이벤트로 주지 않으므로 키를 누를 때마다, 그리고 0.3초마다 확인.
    /// 한국어 사용자는 Caps Lock 으로 한/영을 바꾸므로, 내 입력 소스가 바뀌면 원격도 같은 쪽으로 고르게 한다
    /// (키보다 먼저 보내서 그 키부터 바뀐 입력 소스로 들어간다).
    fn sync_caps_lock(&mut self) {
        #[cfg(target_os = "macos")]
        let on = crate::mac::sys::caps_lock_on();
        if self.caps != Some(on) && self.connected {
            self.caps = Some(on);
            self.send_input(ClientMsg::CapsLock { on });
        }
        #[cfg(target_os = "macos")]
        if self.opts.sync_input_source && self.connected {
            if let Some(ascii) = miles_common::input_source::current_is_ascii() {
                if self.ascii != Some(ascii) {
                    self.ascii = Some(ascii);
                    let vk = miles_common::input_source::vk_for(ascii);
                    self.send_input(ClientMsg::VirtualKey { vk, down: true });
                    self.send_input(ClientMsg::VirtualKey { vk, down: false });
                }
            }
        }
    }

    fn poll_clipboard(&mut self) {
        if !self.opts.clipboard || !self.connected || !self.focused {
            return;
        }
        #[cfg(target_os = "macos")]
        let cc = crate::mac::sys::pasteboard_change_count();
        if cc == self.clip_change {
            return;
        }
        self.clip_change = cc;
        #[cfg(target_os = "macos")]
        let text = crate::mac::sys::pasteboard_text();
        if let Some(text) = text {
            if !text.is_empty() && text.len() <= miles_common::proto::MAX_CLIPBOARD_BYTES && self.clip_last_text.as_deref() != Some(&text) {
                self.send(ClientMsg::Clipboard { text: text.clone() });
                self.clip_last_text = Some(text);
            }
        }
    }

    fn on_clipboard_from_host(&mut self, text: String) {
        if !self.opts.clipboard {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            self.clip_change = crate::mac::sys::set_pasteboard_text(&text);
        }
        self.clip_last_text = Some(text);
    }



    fn count_frame(&mut self) {
        self.frames += 1;
        if !self.opts.stats {
            return;
        }
        let dt = self.stats_at.elapsed().as_secs_f64();
        if dt >= 5.0 {
            let n = self.frames - self.stats_frames;
            log!(
                "수신 {:.1} fps · 왕복 {} · 누적 {} 프레임",
                n as f64 / dt,
                self.rtt.map(|r| format!("{r:.1}ms")).unwrap_or_else(|| "-".into()),
                self.frames
            );
            self.stats_at = Instant::now();
            self.stats_frames = self.frames;
        }
    }

    fn fit_window_once(&mut self, fw: u32, fh: u32) {
        if self.sized_once {
            return;
        }
        self.sized_once = true;
        let Some(w) = &self.window else { return };
        let Some(mon) = w.current_monitor() else { return };
        let sf = mon.scale_factor();
        let ms = mon.size();
        let avail_w = ms.width as f64 / sf * 0.94;
        let avail_h = ms.height as f64 / sf * 0.86;
        let s = (avail_w / fw as f64).min(avail_h / fh as f64);
        let (lw, lh) = ((fw as f64 * s).round(), (fh as f64 * s).round());
        // 제목 표시줄 등 테두리 크기는 현재 창에서 구한다
        let deco_w = w.outer_size().width.saturating_sub(w.inner_size().width) as f64;
        let deco_h = w.outer_size().height.saturating_sub(w.inner_size().height) as f64;
        let _ = w.request_inner_size(LogicalSize::new(lw, lh));
        // 창이 화면 밖으로 넘어가지 않도록 모니터 가운데로 옮긴다
        let mp = mon.position();
        let ow = lw * sf + deco_w;
        let oh = lh * sf + deco_h;
        let x = mp.x as f64 + ((ms.width as f64 - ow) / 2.0).max(0.0);
        let y = mp.y as f64 + ((ms.height as f64 - oh) / 2.0).max(0.0);
        w.set_outer_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
    }
}

impl ApplicationHandler<NetEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        #[allow(unused_mut)]
        let mut attrs = Window::default_attributes()
            .with_title(if self.opts.name.is_empty() { "Miles Desktop".to_string() } else { format!("Miles Desktop — {}", self.opts.name) })
            .with_inner_size(LogicalSize::new(1280.0, 760.0))
            .with_min_inner_size(LogicalSize::new(320.0, 200.0));
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log!("창을 만들 수 없습니다: {e}");
                el.exit();
                return;
            }
        };
        self.window = Some(window.clone());

        if let Some(err) = self.opts.config_error.clone() {
            self.status = err;
            self.update_title();
            return;
        }

        // 렌더러 + 네트워크
        #[allow(unused_mut)]
        let mut sink = VideoSink::Forward;
        #[cfg(target_os = "macos")]
        if !self.opts.soft {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let view = window.window_handle().ok().and_then(|h| match h.as_raw() {
                RawWindowHandle::AppKit(a) => Some(a.ns_view.as_ptr()),
                _ => None,
            });
            match view.map(crate::mac::vt::VtRenderer::new) {
                Some(Ok(r)) => self.renderer = Some(Renderer::Vt(r)),
                Some(Err(e)) => log!("하드웨어 디코더 초기화 실패: {e}"),
                None => log!("NSView 를 얻지 못했습니다"),
            }
        }
        #[cfg(feature = "soft-decode")]
        if self.renderer.is_none() {
            let slot = crate::soft::SharedFrame::default();
            match crate::soft::SoftRenderer::new(window.clone(), slot.clone()) {
                Ok(r) => {
                    self.renderer = Some(Renderer::Soft(r));
                    sink = VideoSink::Soft(crate::soft::SoftDecoder::new(slot));
                }
                Err(e) => log!("소프트웨어 렌더러 초기화 실패: {e}"),
            }
        }
        if self.renderer.is_none() {
            self.status = crate::i18n::render_failed();
            self.update_title();
            return;
        }

        #[cfg(target_os = "macos")]
        {
            self._activity = crate::mac::sys::begin_latency_critical_activity();
        }
        if self.opts.fullscreen {
            window.set_fullscreen(Some(Fullscreen::Borderless(None)));
            self.sized_once = true;
        }
        self.net = Some(net::start(
            self.opts.host.clone(),
            self.opts.key.clone(),
            self.proxy.clone(),
            sink,
            self.opts.state_dir.clone(),
        ));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.release_everything();
                #[cfg(target_os = "macos")]
                self.hotkeys.set(false);
                if let Some(n) = &self.net {
                    n.quit();
                }
                el.exit();
            }
            WindowEvent::RedrawRequested => {
                #[cfg(feature = "soft-decode")]
                if let Some(Renderer::Soft(r)) = &mut self.renderer {
                    r.redraw();
                }
            }
            WindowEvent::Resized(_) => {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
                // 전체 화면 들어가기/나오기 (단축키, 초록 버튼, 메뉴 막대 어느 쪽이든 크기가 바뀐다)
                self.update_capture();
            }
            WindowEvent::Occluded(o) => {
                self.occluded = o;
                self.update_capture();
            }
            // 트랙패드 제스처(핀치, 회전, 스마트 줌, 3·4손가락 스와이프)는 원격으로 보내지 않는다.
            // 3·4손가락 스와이프는 macOS(Dock)가 처리해서 이 창에는 오지도 않는다: 늘 이 Mac 의 Space 전환·미션 컨트롤
            WindowEvent::PinchGesture { .. }
            | WindowEvent::PanGesture { .. }
            | WindowEvent::RotationGesture { .. }
            | WindowEvent::DoubleTapGesture { .. }
            | WindowEvent::TouchpadPressure { .. } => {}
            WindowEvent::Focused(f) => {
                self.focused = f;
                self.update_capture();
                if !f {
                    // 포커스를 잃으면 눌린 키를 모두 떼서 '키 끼임' 방지
                    self.release_everything();
                } else {
                    self.mods = ModifiersState::empty();
                    {
                        self.caps = None;
                        self.ascii = None;
                        self.sync_caps_lock();
                        self.poll_clipboard();
                    }
                }
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                // 포커스 변경 시 winit 이 만들어내는 가짜 키 이벤트는 무시 (ReleaseAll 로 처리)
                if is_synthetic {
                    return;
                }
                let pressed = event.state == ElementState::Pressed;
                match event.physical_key {
                    PhysicalKey::Code(code) => self.on_key(code, pressed, event.repeat, el),
                    // 미션 컨트롤·Spotlight 키: 시스템 단축키를 원격으로 보낼 때만 이 창으로 온다
                    // 누르고 있어도 한 번만 보낸다 (되풀이하면 원격에서 열렸다 닫혔다 한다)
                    PhysicalKey::Unidentified(NativeKeyCode::MacOS(kc)) if !event.repeat => {
                        self.apply_key(map_native(kc as u32), pressed, false)
                    }
                    _ => {}
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(p) = self.to_frame(position) {
                    if self.last_mouse != Some(p) {
                        self.last_mouse = Some(p);
                        self.send_input(ClientMsg::MouseMove { x: p.0, y: p.1 });
                    }
                }
            }
            WindowEvent::MouseInput { state, button: b, .. } => {
                let id = match b {
                    MouseButton::Left => button::LEFT,
                    MouseButton::Right => button::RIGHT,
                    MouseButton::Middle => button::MIDDLE,
                    MouseButton::Back => button::BACK,
                    MouseButton::Forward => button::FORWARD,
                    MouseButton::Other(_) => return,
                };
                if state == ElementState::Pressed {
                    self.flush_pending_win();
                }
                self.send_input(ClientMsg::MouseButton { button: id, down: state == ElementState::Pressed });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let speed = self.opts.scroll_speed;
                let (dx, dy) = match delta {
                    // 마우스 휠: 한 칸 = 120
                    MouseScrollDelta::LineDelta(x, y) => (x as f64 * 120.0 * speed, y as f64 * 120.0 * speed),
                    // 트랙패드: 픽셀 단위 → 약 40pt 를 한 칸으로 (부드러운 스크롤)
                    MouseScrollDelta::PixelDelta(p) => {
                        let sf = self.window.as_ref().map(|w| w.scale_factor()).unwrap_or(1.0);
                        (p.x / sf * 3.0 * speed, p.y / sf * 3.0 * speed)
                    }
                };
                self.scroll_acc.0 += dx;
                self.scroll_acc.1 += dy;
                let ix = self.scroll_acc.0.trunc() as i32;
                let iy = self.scroll_acc.1.trunc() as i32;
                if ix != 0 || iy != 0 {
                    self.scroll_acc.0 -= ix as f64;
                    self.scroll_acc.1 -= iy as f64;
                    // ⌘ 를 누른 채 스크롤(확대 등)하면 보류 중인 ⌘ 를 먼저 누른다 (키·클릭과 같게)
                    self.flush_pending_win();
                    // winit: +x = 내용이 오른쪽으로(왼쪽 스크롤) / Windows HWHEEL: +는 오른쪽 스크롤
                    self.send_input(ClientMsg::Wheel { dx: -ix, dy: iy });
                }
            }
            _ => {}
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: NetEvent) {
        match event {
            NetEvent::Status(s) => {
                self.status = s;
            }
            NetEvent::Connected { host_name, width, height, monitor, monitor_count } => {
                let first = !self.connected;
                self.connected = true;
                self.host_name = host_name;
                self.frame = Some((width as u32, height as u32));
                self.monitor = (monitor, monitor_count);
                self.status.clear();
                self.fit_window_once(width as u32, height as u32);
                self.log_state(format!("원격 화면 {width}x{height} (모니터 {}/{monitor_count})", monitor + 1));
                self.update_capture();
                if first {
                    // 연결 직후 Caps Lock 상태를 한 번 맞춤.
                    // 클립보드는 연결 전에 복사해 둔 내용을 보내지 않고, 연결된 뒤에 복사한 것부터 보낸다
                    #[cfg(target_os = "macos")]
                    {
                        self.clip_change = crate::mac::sys::pasteboard_change_count();
                    }
                    self.caps = None;
                    self.ascii = None;
                    if self.focused {
                        self.sync_caps_lock();
                    }
                }
            }
            NetEvent::Fatal(e) => {
                self.connected = false;
                self.update_capture();
                if self.opts.exit_on_fatal {
                    eprintln!("FATAL: {e}");
                    self.release_everything();
                    std::process::exit(2);
                }
                self.status = e;
            }
            NetEvent::Disconnected(reason) => {
                self.connected = false;
                self.update_capture();
                // reason 은 이미 "연결 끊김: …", "연결 실패: …" 처럼 번역된 전체 문장
                self.log_state(reason.clone());
                self.status = reason;
                self.rtt = None;
            }
            NetEvent::Video { seq, width, height, keyframe, data } => {
                self.frame = Some((width as u32, height as u32));
                #[allow(unused_mut)]
                let mut ok = true;
                #[cfg(target_os = "macos")]
                if let Some(Renderer::Vt(r)) = &mut self.renderer {
                    ok = r.submit(&data, keyframe).is_ok();
                }
                let _ = (&data, keyframe);
                // 흐름 제어: 디코더에 넣은 즉시 ACK
                self.send(ClientMsg::FrameAck { seq });
                if !ok {
                    self.request_keyframe();
                }
                self.count_frame();
            }
            NetEvent::SoftFrame { width, height } => {
                self.frame = Some((width as u32, height as u32));
                self.count_frame();
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            NetEvent::CursorShape { id, width, height, hot_x, hot_y, rgba } => {
                match CustomCursor::from_rgba(rgba, width, height, hot_x, hot_y) {
                    Ok(src) => {
                        let c = el.create_custom_cursor(src);
                        if let Some(w) = &self.window {
                            w.set_cursor(c.clone());
                        }
                        self.cursors.insert(id, c);
                        // 호스트는 최근 CURSOR_CACHE_LIMIT 개의 id 만 다시 쓴다: 그보다 오래된 커서는 정리
                        let lim = miles_common::CURSOR_CACHE_LIMIT;
                        if self.cursors.len() > lim as usize * 2 {
                            self.cursors.retain(|&k, _| k <= id && k + lim > id);
                        }
                    }
                    Err(e) => log!("커서 모양 오류: {e}"),
                }
            }
            NetEvent::CursorSet { id } => {
                if let (Some(w), Some(c)) = (&self.window, self.cursors.get(&id)) {
                    w.set_cursor(c.clone());
                } else if let Some(w) = &self.window {
                    w.set_cursor(CursorIcon::Default);
                }
            }
            NetEvent::CursorVisible(v) => {
                if self.host_cursor_visible != v {
                    self.host_cursor_visible = v;
                    if let Some(w) = &self.window {
                        w.set_cursor_visible(v);
                    }
                }
            }
            NetEvent::Clipboard(text) => self.on_clipboard_from_host(text),
            NetEvent::HostStatus(s) => {
                // 로그는 호스트가 보낸 그대로(대시보드가 읽음), 창 제목은 지금 언어로
                if !s.is_empty() {
                    self.log_state(format!("호스트: {s}"));
                }
                self.status = crate::i18n::host_status(&s);
            }
            NetEvent::Rtt(r) => {
                self.rtt = Some(match self.rtt {
                    Some(old) => old * 0.6 + r * 0.4,
                    None => r,
                });
            }
        }
        self.update_title();
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.next_poll {
            self.next_poll = now + Duration::from_millis(300);
            #[cfg(target_os = "macos")]
            if self.focused && self.connected {
                self.sync_caps_lock();
                self.poll_clipboard();
                // 놓친 전체 화면 변화나 나중에 준 손쉬운 사용 권한을 반영
                self.update_capture();
            }
        }
        if self.focused && self.connected {
            el.set_control_flow(ControlFlow::WaitUntil(self.next_poll));
        } else {
            el.set_control_flow(ControlFlow::Wait);
        }
    }
}
