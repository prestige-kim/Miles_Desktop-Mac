//! Miles Desktop 클라이언트 (macOS 전용).
//!
//! 사용법:
//!   Miles_Desktop_Client                 설정 파일로 접속
//!                             (macOS: ~/.config/miles_desktop/client.conf, Windows: %APPDATA%\Miles_Desktop\client.conf)
//!   Miles_Desktop_Client --setup         접속 주소/키를 묻고 설정 파일 생성
//!   Miles_Desktop_Client --host H --key K
//!   Miles_Desktop_Client --host H        (접속 키는 MILES_KEY 환경 변수로: 대시보드가 이렇게 연다)
//!   Miles_Desktop_Client --soft          (macOS, soft-decode 빌드) 소프트웨어 디코딩 사용
//!
//! 단축키 (macOS: Control+Option+Command, Windows: Ctrl+Alt+Win 과 함께):
//!   F  전체 화면 전환     M  다음 모니터     Q  종료

#[cfg(not(target_os = "macos"))]
compile_error!("이 포크는 macOS 전용입니다.");

mod app;
mod capture;
mod i18n;
mod keymap;
#[cfg(target_os = "macos")]
mod mac;
mod net;
#[cfg(feature = "soft-decode")]
mod soft;

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use miles_common::config::Config;
use winit::event_loop::EventLoop;

use crate::app::{App, ClientOptions};
use crate::keymap::{CommandAs, KeyOptions};
use crate::net::NetEvent;

const CONFIG_TEMPLATE: &str = r#"# Miles Desktop 클라이언트 설정

# 원격 컴퓨터 주소 (NetBird IP 권장, 예: 100.92.10.1 또는 100.92.10.1:47800)
host = "__HOST__"

# 접속 키 (원격 컴퓨터 Miles_Desktop_Host.conf 의 key 와 같아야 함)
key = "__KEY__"

# Command(⌘) 키: win = Windows 키 / ctrl = Ctrl 키 (⌘C·⌘V 로 복사·붙여넣기)
command_key = win

# 오른쪽 ⌘ 를 한/영 전환 키로 사용
right_command_hangul = true

# 이 Mac 의 입력 소스(한국어/ABC)를 원격 Mac 도 따라가게 함 (Caps Lock 으로 한/영 전환)
sync_input_source = true

# 오른쪽 ⌥ 를 한자 키로 사용 (false 면 오른쪽 Alt)
right_option_hanja = false

# 스크롤 속도 배율 (트랙패드가 너무 빠르면 0.5 등으로)
scroll_speed = 1.0

# 텍스트 클립보드 동기화
clipboard = true

# 시작할 때 전체 화면
fullscreen = false

# 시스템 단축키(⌘Tab, ⌘Space, Ctrl+←/→, Ctrl+↑, ⌘⇧3/4, 미션 컨트롤·Spotlight 키)
#   fullscreen = 원격 창이 전체 화면이고 앞에 있을 때 원격 Mac 으로 보냄 (손쉬운 사용 권한 필요)
#   off        = 늘 이 Mac 이 처리
# 트랙패드 3·4손가락 제스처는 설정과 상관없이 늘 이 Mac 이 처리합니다 (전체 화면에서 빠져나오는 길)
system_shortcuts = fullscreen
"#;


#[cfg(target_os = "macos")]
const HOTKEY_MODS: &str = "Control+Option+Command";
#[cfg(not(target_os = "macos"))]
const HOTKEY_MODS: &str = "Ctrl+Alt+Win";

fn config_path(args: &[String]) -> PathBuf {
    if let Some(p) = args.iter().position(|a| a == "--config").and_then(|i| args.get(i + 1)) {
        return PathBuf::from(p);
    }
    let (path, old) = {
        let base = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".config");
        (base.join("miles_desktop").join("client.conf"), base.join("remotedesk").join("client.conf"))
    };
    // 예전 이름(RemoteDesk)으로 만든 설정만 있으면 그것을 계속 쓴다
    if !path.exists() && old.exists() {
        return old;
    }
    path
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn prompt(label: &str) -> String {
    print!("{label}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    line.trim().to_string()
}

fn run_setup(path: &Path) -> bool {
    println!("Miles Desktop 클라이언트 설정");
    println!("(원격 컴퓨터의 Miles Desktop 대시보드에 주소와 접속 키가 표시됩니다)\n");
    let host = prompt("원격 컴퓨터 주소 (예: 100.101.102.103): ");
    let key = prompt("접속 키: ");
    if host.is_empty() || key.is_empty() {
        eprintln!("주소와 키를 모두 입력해야 합니다.");
        return false;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = CONFIG_TEMPLATE.replace("__HOST__", &host).replace("__KEY__", &key);
    // 접속 키가 들어 있으므로 처음부터 0600 으로 쓴다 (잠깐이라도 다른 사용자가 읽을 수 있는 순간이 없게)
    match miles_common::private_file::write_private(path, text.as_bytes()) {
        Ok(()) => {
            println!("\n저장했습니다: {}", path.display());
            true
        }
        Err(e) => {
            eprintln!("설정 파일 저장 실패: {e}");
            false
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "Miles Desktop 클라이언트 {}\n\n\
             Miles_Desktop_Client                  설정 파일로 접속\n\
             Miles_Desktop_Client --setup          접속 주소/키 설정\n\
             Miles_Desktop_Client --host H --key K 설정 파일 없이 접속 (키는 MILES_KEY 환경 변수로도)\n\
             Miles_Desktop_Client --name 이름      창 제목에 쓸 기기 이름\n\
             Miles_Desktop_Client --config PATH    다른 설정 파일 사용\n\
             Miles_Desktop_Client --soft           소프트웨어 디코딩 (macOS soft-decode 빌드에서만)\n\
             Miles_Desktop_Client --fullscreen     전체 화면으로 시작\n\
             Miles_Desktop_Client --view-only      보기만 (키보드/마우스를 보내지 않음)\n\
             Miles_Desktop_Client --stats          5초마다 수신 fps/지연 출력\n\
             Miles_Desktop_Client --state-dir DIR  상태 폴더 (대시보드가 넘겨줌)\n\
             Miles_Desktop_Client --lang ko        창 제목의 언어 (ko zh ja en ru es de fr, 기본: 상태 폴더의 ui-lang)\n\n\
             단축키 ({HOTKEY_MODS} +): F 전체 화면, M 다음 모니터, Q 종료",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }

    let path = config_path(&args);
    if args.iter().any(|a| a == "--setup") {
        if !run_setup(&path) {
            std::process::exit(1);
        }
        println!("이제 Miles_Desktop_Client 를 실행하면 접속합니다.");
        return;
    }

    let env_key = std::env::var("MILES_KEY").ok().filter(|k| !k.trim().is_empty());
    let has_cli = arg_value(&args, "--host").is_some() && (arg_value(&args, "--key").is_some() || env_key.is_some());
    if !path.exists() && !has_cli && std::io::stdin().is_terminal() && !run_setup(&path) {
        std::process::exit(1);
    }
    let cfg = Config::load(&path).unwrap_or_default();

    let state_dir = arg_value(&args, "--state-dir")
        .map(PathBuf::from)
        .unwrap_or_else(miles_common::presence::default_state_dir);
    // 창 제목의 언어: --lang (대시보드가 넘겨줌) → 상태 폴더의 ui-lang → 한국어
    i18n::init(arg_value(&args, "--lang").as_deref(), &state_dir);

    let host = arg_value(&args, "--host").or_else(|| cfg.str("host").map(String::from)).unwrap_or_default();
    let key = arg_value(&args, "--key").or(env_key).or_else(|| cfg.str("key").map(String::from)).unwrap_or_default();
    let config_error = if host.is_empty() || key.is_empty() {
        Some(i18n::config_needed(&path.display()))
    } else {
        None
    };

    let opts = ClientOptions {
        host: net::normalize_addr(&host),
        key,
        keys: KeyOptions {
            command_as: if cfg.string_or("command_key", "win").eq_ignore_ascii_case("ctrl") {
                CommandAs::Ctrl
            } else {
                CommandAs::Win
            },
            right_command_hangul: cfg.bool_or("right_command_hangul", true),
            right_option_hanja: cfg.bool_or("right_option_hanja", false),
        },
        scroll_speed: cfg.f64_or("scroll_speed", 1.0).clamp(0.05, 20.0),
        clipboard: cfg.bool_or("clipboard", true),
        sync_input_source: cfg.bool_or("sync_input_source", true),
        view_only: args.iter().any(|a| a == "--view-only"),
        soft: args.iter().any(|a| a == "--soft"),
        fullscreen: args.iter().any(|a| a == "--fullscreen") || cfg.bool_or("fullscreen", false),
        system_shortcuts: capture::SystemShortcuts::parse(&cfg.string_or("system_shortcuts", "fullscreen")),
        name: arg_value(&args, "--name").unwrap_or_default(),
        exit_on_fatal: args.iter().any(|a| a == "--exit-on-fatal"),
        stats: args.iter().any(|a| a == "--stats"),
        config_error,
        state_dir,
    };
    // 연결 창이 열려 있는 동안 이 기기의 호스트는 원격 제어를 받지 않는다 (common::presence)
    let _beacon = miles_common::presence::ClientBeacon::start(&opts.state_dir);

    #[allow(unused_mut)]
    let mut builder = EventLoop::<NetEvent>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        // 기본 메뉴를 끄면 ⌘Q, ⌘H 등이 맥에서 가로채이지 않고 윈도우로 전달된다
        builder.with_activation_policy(ActivationPolicy::Regular).with_default_menu(false);
    }
    let event_loop = match builder.build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("이벤트 루프 생성 실패: {e}");
            std::process::exit(1);
        }
    };
    let mut app = App::new(opts, event_loop.create_proxy());
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("오류: {e}");
    }
}
