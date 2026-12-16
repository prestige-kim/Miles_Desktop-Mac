//! Miles Desktop 호스트 (macOS 전용).
//!
//! 사용법:
//!   Miles_Desktop_Host                 설정 파일(Miles_Desktop_Host.conf)로 실행
//!                           (~/Library/Application Support/Miles_Desktop)
//!   Miles_Desktop_Host --new-key       새 접속 키를 만들어 설정 파일에 저장
//!   Miles_Desktop_Host --config PATH   다른 설정 파일 사용

mod convert;
mod cursor;
mod encoder;
mod hub;
mod security;
mod platform;
mod session;
mod types;

fn main() {
    app::main();
}

mod app {
    use std::io::ErrorKind;
    use std::net::{IpAddr, TcpListener, UdpSocket};
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use miles_common::config::Config;
    use miles_common::log;
    use miles_common::netbird;
    use miles_common::secure::{self, HandshakeError};

    use crate::encoder::{EncodeSettings, RcMode};
    use crate::hub::{self, Hub};
    use crate::platform::sys;
    use crate::security::{self, Listen};
    use crate::session::{self, Downscale, HostSettings};

    const DEFAULT_CONFIG: &str = r#"# Miles Desktop 호스트 설정
# 수정 후 호스트를 다시 시작하면 적용됩니다.

# 접속을 받을 주소:포트
#   netbird:47800    NetBird 주소(100.x.y.z)에서만 받기 (권장. NetBird 가 연결될 때까지 기다림)
#   0.0.0.0:47800    모든 네트워크 (같은 공유기의 다른 기기도 접속 시도 가능)
listen = netbird:47800

# 접속을 허용할 기기 (쉼표로 구분). NetBird 기기 이름(fqdn 첫 부분) 또는 100.x.y.z 주소
# 비워 두면 접속 키만 맞으면 어느 기기든 허용. 예: allow = mac-air, 100.64.0.2
allow =

# 원격 세션이 시작·끝날 때 이 Mac 에 알림을 띄우고, 세션 동안 메뉴 막대에 '원격 제어 중' 표시
notify_sessions = true

# 잠자기 방지
#   always   공유가 켜져 있는 동안 Mac 이 잠들지 않게 한다 (화면은 꺼질 수 있음). 상시 켜 둔 Mac 용
#   session  누가 접속해 있는 동안만 (원래 동작)
keep_awake = always

# 접속 키 (클라이언트 설정과 똑같아야 함). 바꾸려면 Miles_Desktop_Host --new-key
key = "__KEY__"

# 처음 보여줄 모니터 번호 (0 = 주 모니터). 클라이언트에서 Ctrl+Option+Cmd+M 으로 전환
monitor = 0

# 최대 초당 프레임 수
max_fps = 60

# 목표 비트레이트 (kbps). 화면이 정지해 있으면 거의 0 으로 내려갑니다.
# 회선이 느리면 8000 정도로 낮추세요.
bitrate_kbps = 20000

# 화질 범위 (QP, 낮을수록 선명/용량 큼). 글자 위주 작업이면 기본값 권장
qp_min = 12
qp_max = 36

# 해상도 축소: auto (4K 이상이면 1/2) | off | half
downscale = auto

# 텍스트 클립보드 동기화
clipboard = true

# 응답(ACK) 대기 중 허용할 최대 프레임 수. 지연이 크면 늘리고, 끊김이 많으면 줄이세요.
max_inflight = 3

# 접속한 기기의 Ctrl 을 이 Mac 의 Command 로 보냅니다.
# false 면 자리 그대로: Ctrl → Control, ⌘ → Command, Option → Option (Mac 끼리는 false 권장)
ctrl_as_command = false
"#;

    /// 패킷을 보내지 않고 라우팅 테이블로 로컬 IP 를 알아낸다.
    fn route_ip(target: &str) -> Option<IpAddr> {
        let s = UdpSocket::bind("0.0.0.0:0").ok()?;
        s.connect(target).ok()?;
        s.local_addr().ok().map(|a| a.ip())
    }

    /// NetBird 상태에서 접속을 받을 주소. 받을 수 없으면 활동 기록에 남길 이유
    fn netbird_listen_ip(status: Result<netbird::Status, netbird::StatusError>) -> Result<IpAddr, String> {
        let s = status.map_err(|e| e.to_string())?;
        if let Some(ip) = s.listen_ip() {
            return Ok(ip);
        }
        Err(match s.daemon.as_str() {
            "NeedsLogin" | "LoginFailed" | "SessionExpired" => {
                format!("NetBird 로그인이 필요합니다 (상태: {}). 메뉴 막대의 NetBird 에서 로그인하세요", s.daemon)
            }
            "Idle" => "NetBird 가 꺼져 있습니다. 메뉴 막대의 NetBird 에서 Connect 를 누르세요".into(),
            "Connecting" => "NetBird 가 연결 중입니다".into(),
            _ => "NetBird 주소가 없습니다 (NetBird 가 연결되어 있는지 확인)".into(),
        })
    }

    /// NetBird 가 이 Mac 에 준 IPv4 주소 (`netbird status --json`)
    fn netbird_ip() -> Result<IpAddr, String> {
        netbird_listen_ip(netbird::status())
    }

    /// Miles Desktop 대시보드가 만드는 '꺼짐' 표시 파일.
    /// 관리자 권한 없이 켜고 끌 수 있도록 사용자 상태 폴더에 둔다
    /// (~/Library/Application Support/Miles_Desktop).
    /// 파일이 있으면 접속을 받지 않으며, 컴퓨터를 다시 켜도 꺼진 상태가 유지된다.
    /// MILES_STATE_DIR 환경 변수가 있으면 그곳 (개발·시험용: 설치된 호스트와 분리)
    fn state_dir_override() -> Option<PathBuf> {
        std::env::var_os("MILES_STATE_DIR").map(PathBuf::from)
    }

    fn disabled_flag() -> PathBuf {
        state_dir_override().unwrap_or_else(sys::default_state_dir).join("host-disabled")
    }

    /// 진행 중인 연결(핸드셰이크·대기·세션) 수
    static CONNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    const MAX_CONNS: usize = 24;

    struct ConnSlot;

    impl ConnSlot {
        fn take() -> Option<ConnSlot> {
            let n = CONNS.fetch_add(1, Ordering::SeqCst);
            if n >= MAX_CONNS {
                CONNS.fetch_sub(1, Ordering::SeqCst);
                return None;
            }
            Some(ConnSlot)
        }
    }

    impl Drop for ConnSlot {
        fn drop(&mut self) {
            CONNS.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn print_help() {
        println!(
            "Miles Desktop 호스트 {}\n\n\
             Miles_Desktop_Host                 실행 (설정: {})\n\
             Miles_Desktop_Host --new-key       새 접속 키 생성\n\
             Miles_Desktop_Host --config PATH   다른 설정 파일 사용",
            env!("CARGO_PKG_VERSION"),
            sys::default_config_path().display()
        );
    }

    pub fn main() {
        sys::init_process();

        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.iter().any(|a| a == "-h" || a == "--help") {
            print_help();
            return;
        }
        let config_path = args
            .iter()
            .position(|a| a == "--config")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            .unwrap_or_else(sys::default_config_path);

        if !config_path.exists() {
            if let Some(dir) = config_path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let text = DEFAULT_CONFIG.replace("__KEY__", &secure::generate_key());
            if let Err(e) = security::write_private(&config_path, text.as_bytes()) {
                eprintln!("설정 파일을 만들 수 없습니다 ({}): {e}", config_path.display());
                std::process::exit(1);
            }
            println!("새 설정 파일을 만들었습니다: {}", config_path.display());
        }
        if args.iter().any(|a| a == "--new-key") {
            let key = secure::generate_key();
            match security::write_key(&config_path, &key) {
                // 출력이 로그 파일이나 다른 프로그램으로 가면 키를 남기지 않는다
                Ok(()) if std::io::IsTerminal::is_terminal(&std::io::stdout()) => {
                    println!("새 접속 키: {key}\n(클라이언트 설정의 key 도 바꿔주세요)")
                }
                Ok(()) => println!("새 접속 키를 설정 파일에 저장했습니다: {} (클라이언트 설정의 key 도 바꿔주세요)", config_path.display()),
                Err(e) => eprintln!("키 저장 실패: {e}"),
            }
            return;
        }

        // 설정 파일에는 접속 키가 있다: 권한이 0600 보다 넓으면 고친다
        let mut security_notes = Vec::new();
        for p in std::iter::once(config_path.clone()).chain(security::backup_paths(&config_path)) {
            if let Ok(Some(old)) = security::ensure_private(&p) {
                security_notes.push(format!("보안: {} 의 권한을 {old:o} 에서 600 으로 고쳤습니다 (접속 키 보호)", p.display()));
            }
        }
        // listen = 0.0.0.0 이나 tailscale:<포트> 이던 예전 설정은 한 번만 netbird:<포트> 로 옮긴다 (원본은 .bak)
        security_notes.extend(security::migrate_listen_file(&config_path));
        for n in &security_notes {
            println!("⚠ {n}");
        }

        let cfg = match Config::load(&config_path) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("설정 파일을 읽을 수 없습니다 ({}): {e}", config_path.display());
                std::process::exit(1);
            }
        };
        #[cfg(target_os = "macos")]
        crate::platform::input::set_ctrl_as_command(cfg.bool_or("ctrl_as_command", false));
        let encode = EncodeSettings {
            bitrate_kbps: cfg.u32_or("bitrate_kbps", 20_000).clamp(500, 200_000),
            fps: cfg.u32_or("max_fps", 60).clamp(5, 240),
            qp_min: cfg.u32_or("qp_min", 12).min(51) as u8,
            qp_max: cfg.u32_or("qp_max", 36).min(51) as u8,
            rc: cfg.str("rate_control").and_then(RcMode::parse).unwrap_or(RcMode::Bitrate),
            threads: cfg.u32_or("encoder_threads", 4).clamp(1, 16) as u16,
            complexity: cfg.u32_or("encoder_complexity", 0).min(2) as u8,
            screen: cfg.string_or("content", "camera") == "screen",
        };
        let settings = HostSettings {
            monitor: cfg.u32_or("monitor", 0) as usize,
            encode,
            downscale: match cfg.string_or("downscale", "auto").to_ascii_lowercase().as_str() {
                "off" | "none" | "full" => Downscale::Off,
                "half" | "2" => Downscale::Half,
                _ => Downscale::Auto,
            },
            clipboard: cfg.bool_or("clipboard", true),
            max_inflight: cfg.u32_or("max_inflight", 3).clamp(1, 16) as usize,
            host_name: sys::host_name(),
            notify_sessions: cfg.bool_or("notify_sessions", true),
        };

        let key = match cfg.str("key") {
            Some(k) if !k.trim().is_empty() => k.to_string(),
            _ => {
                eprintln!("설정 파일에 key 가 없습니다. Miles_Desktop_Host --new-key 로 만드세요.");
                std::process::exit(1);
            }
        };
        // 직접 정한 키가 짧으면 접속을 받지 않는다 (프로세스는 살아 있으면서 대시보드에 이유를 보여 준다.
        // 종료하면 launchd 가 10초마다 다시 띄우기만 하고 이유가 보이지 않는다)
        let key_problem = security::check_key(&key).err();
        if let Some(p) = &key_problem {
            eprintln!("⚠ {p}");
        }

        // always(기본): 공유가 켜져 있는 동안 잠자기 방지 / session: 접속 중에만
        let keep_awake_always = !cfg.string_or("keep_awake", "always").eq_ignore_ascii_case("session");
        let mut listen = security::parse_listen(&cfg.string_or("listen", security::DEFAULT_LISTEN));
        if let Some(p) = args.iter().position(|a| a == "--port").and_then(|i| args.get(i + 1)).and_then(|p| p.parse::<u16>().ok()) {
            listen = match listen {
                Listen::Netbird(_) => Listen::Netbird(p),
                Listen::Addr(_) => Listen::Addr(format!("0.0.0.0:{p}")),
            };
        }
        if state_dir_override().is_none() && sys::already_running() {
            eprintln!("Miles Desktop 호스트가 이미 실행 중입니다. (켜기/끄기는 Miles Desktop 대시보드에서)");
            std::process::exit(1);
        }
        let flag = Arc::new(disabled_flag());
        let gate = Arc::new(security::AllowGate::with_netbird(security::AllowList::parse(&cfg.string_or("allow", ""))));
        let port = match &listen {
            Listen::Netbird(p) => *p,
            Listen::Addr(a) => a.rsplit(':').next().and_then(|p| p.parse::<u16>().ok()).unwrap_or(miles_common::DEFAULT_PORT),
        };

        println!("──────────────────────────────────────────────");
        println!(" Miles Desktop 호스트 {}  ·  포트 {port}", env!("CARGO_PKG_VERSION"));
        println!("──────────────────────────────────────────────");
        println!(" 설정 파일 : {}", config_path.display());
        // 백그라운드 실행(작업 스케줄러, LaunchAgent)에서는 출력이 로그 파일로 가므로 키를 남기지 않는다
        if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
            println!(" 접속 키   : {}", key.trim());
        } else {
            println!(" 접속 키   : (설정 파일 참고)");
        }
        match netbird_ip() {
            Ok(ip) => println!(" NetBird   : {ip}:{port}"),
            Err(e) if matches!(listen, Listen::Netbird(_)) => println!(" NetBird   : {e}"),
            Err(_) => {}
        }
        match &listen {
            Listen::Netbird(_) => println!(" 수신 범위 : NetBird 주소에서만"),
            Listen::Addr(_) => {
                if let Some(ip) = route_ip("8.8.8.8:80") {
                    println!(" LAN       : {ip}:{port}");
                }
            }
        }
        let warnings = sys::permission_warnings();
        if !warnings.is_empty() {
            println!();
            for (i, w) in warnings.iter().enumerate() {
                println!(" {}{w}", if i == 0 { "⚠ " } else { "  " });
            }
        }
        if gate.active() {
            println!(" 허용 기기 : {}", cfg.string_or("allow", ""));
        }
        println!(" 켜기/끄기 : 'Miles Desktop' 대시보드");
        println!(" 꺼짐 표시 : {}", flag.display());
        println!("──────────────────────────────────────────────");

        let settings = Arc::new(settings);
        let hub = Arc::new(Hub::default());
        if let Some(dir) = flag.parent() {
            hub.set_state_dir(dir.to_path_buf());
        }
        hub::spawn_status_writer(
            hub.clone(),
            flag.with_file_name("host-status.json"),
            port,
            settings.host_name.clone(),
        );
        // macOS: 권한이 없으면 대시보드의 활동 기록에도 남긴다
        #[cfg(target_os = "macos")]
        for w in warnings.iter().filter(|w| !w.starts_with(' ')) {
            hub.event("error", w.clone());
        }
        for n in security_notes {
            hub.event("error", n);
        }
        if let Some(p) = key_problem {
            hub.set_note(&p);
            hub.event("error", p);
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
        let limiter = Arc::new(Mutex::new(security::Limiter::default()));
        // 접속 키: 기본 키(설정의 key) + 기기별 키(host-keys.conf). 파일이 바뀌면 다시 읽는다
        let mut key_loader = security::KeyLoader::new(flag.with_file_name(miles_common::keyring::FILE_NAME), &key);
        let keys: Arc<std::sync::RwLock<Arc<Vec<security::ActiveKey>>>> = Arc::new(Default::default());
        let mut reload_keys = |hub: &Hub| {
            let prev = keys.read().unwrap().clone();
            let Some(r) = key_loader.reload_if_changed(&prev) else { return };
            for n in r.notes {
                hub.event("error", n);
            }
            let first = prev.is_empty();
            if !first {
                for name in &r.added {
                    hub.event("on", format!("기기별 키 추가: {name}"));
                }
                for name in &r.removed {
                    hub.event("off", format!("기기별 키 철회: {name} (이 키로는 더 접속할 수 없습니다)"));
                }
            }
            let ids = r.keys.iter().map(|k| k.id).collect();
            *keys.write().unwrap() = Arc::new(r.keys);
            if let Some(name) = hub.set_valid_keys(ids) {
                hub.event("off", format!("철회된 키('{name}')로 제어 중이던 연결을 끊었습니다"));
            }
        };
        reload_keys(&hub);

        // 접속 대기 루프. '꺼짐' 표시 파일을 주기적으로 확인해서
        // 꺼지면 포트를 닫고 현재 연결을 끊으며, 다시 켜지면 포트를 연다.
        let mut listener: Option<TcpListener> = None;
        let mut disabled: Option<bool> = None;
        let mut last_check = Instant::now() - Duration::from_secs(1);
        let mut bind_error_logged = false;
        let mut awake: Option<sys::IdleSleepGuard> = None;
        // NetBird 모드: 지금 bind 한 주소, 마지막으로 주소를 다시 확인한 시각
        let mut bound_ip: Option<IpAddr> = None;
        let mut last_ip_check = Instant::now();
        loop {
            if last_check.elapsed() >= Duration::from_millis(400) {
                last_check = Instant::now();
                let now = flag.exists();
                reload_keys(&hub);
                if disabled != Some(now) {
                    disabled = Some(now);
                    hub.disabled.store(now, Ordering::SeqCst);
                    if now {
                        listener = None;
                        hub.kick_all();
                        hub.set_note("");
                        hub.event("off", "꺼짐: 접속을 받지 않습니다".into());
                    }
                }
                // 상시 호스트 모드: 공유가 켜져 있는 동안 잠자기 방지 (caffeinate 가 끝나 있으면 다시 띄움)
                if keep_awake_always && disabled == Some(false) {
                    if !awake.as_mut().is_some_and(|g| g.alive()) {
                        let first = awake.is_none();
                        awake = sys::IdleSleepGuard::new();
                        if first && awake.is_some() {
                            hub.event("on", "잠자기 방지: 공유가 켜져 있는 동안 Mac 이 잠들지 않습니다".into());
                        }
                    }
                } else {
                    awake = None;
                }
            }
            if disabled == Some(true) {
                std::thread::sleep(Duration::from_millis(400));
                continue;
            }
            // NetBird 주소가 바뀌었으면(다른 계정으로 다시 로그인 등) 새 주소로 다시 연다.
            // 잠깐 연결이 끊긴 것(주소 없음)으로는 닫지 않는다
            if let (Listen::Netbird(_), Some(_)) = (&listen, listener.as_ref()) {
                if last_ip_check.elapsed() >= Duration::from_secs(10) {
                    last_ip_check = Instant::now();
                    let now_ip = netbird_ip().ok();
                    if now_ip.is_some() && now_ip != bound_ip {
                        hub.event("on", format!("NetBird 주소가 바뀌어 다시 엽니다: {:?} → {:?}", bound_ip, now_ip));
                        listener = None;
                    }
                }
            }
            let Some(l) = listener.as_ref() else {
                let addr = match &listen {
                    Listen::Addr(a) => Ok(a.clone()),
                    Listen::Netbird(p) => netbird_ip()
                        .map(|ip| format!("{ip}:{p}"))
                        .map_err(|e| std::io::Error::new(ErrorKind::AddrNotAvailable, e)),
                };
                let shown = addr.as_ref().cloned().unwrap_or_else(|_| format!("netbird:{port}"));
                match addr.and_then(|a| TcpListener::bind(&a)).and_then(|l| l.set_nonblocking(true).map(|_| l)) {
                    Ok(l) => {
                        bound_ip = l.local_addr().ok().map(|a| a.ip());
                        last_ip_check = Instant::now();
                        listener = Some(l);
                        bind_error_logged = false;
                        hub.set_note("");
                        hub.event("on", format!("켜짐: 접속 대기 중 (포트 {port})"));
                    }
                    Err(e) => {
                        if !bind_error_logged {
                            hub.set_note(&format!("포트 {port} 를 열 수 없습니다: {e}"));
                            hub.event("error", format!("{shown} 에서 대기할 수 없습니다: {e} (2초마다 다시 시도)"));
                            bind_error_logged = true;
                        }
                        std::thread::sleep(Duration::from_secs(2));
                    }
                }
                continue;
            };
            let (stream, peer) = match l.accept() {
                Ok(x) => x,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                Err(e) => {
                    log!("accept 실패: {e}");
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                }
            };
            // 대기 소켓이 non-blocking 이므로 받은 소켓은 다시 blocking 으로
            if stream.set_nonblocking(false).is_err() {
                continue;
            }
            // 동시에 처리하는 연결 수 제한 (연결이 몰려도 스레드·메모리가 끝없이 늘지 않도록)
            let Some(slot) = ConnSlot::take() else {
                log!("동시 연결이 너무 많아 거부: {peer}");
                continue;
            };
            let settings = settings.clone();
            let keys = keys.read().unwrap().clone();
            let hub = hub.clone();
            let limiter = limiter.clone();
            let gate = gate.clone();
            std::thread::spawn(move || {
                let _slot = slot;
                // 허용 목록: 핸드셰이크(키 확인) 전에 주소로 먼저 거른다
                if !gate.check(peer.ip()) {
                    if gate.should_log(peer.ip()) {
                        hub.event("blocked", format!("허용 목록에 없는 기기의 접속 거부: {}", hub::device_name(peer.ip())));
                    }
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    return;
                }
                let block = limiter.lock().unwrap().check(peer.ip(), Instant::now());
                let psks: Vec<[u8; 32]> = keys.iter().map(|k| k.psk).collect();
                match secure::host_handshake_multi(stream, &psks, block != security::Block::No) {
                    Ok((ch, i)) => {
                        let key = &keys[i];
                        limiter.lock().unwrap().success(peer.ip());
                        if hub.disabled.load(Ordering::SeqCst) {
                            log!("꺼짐 상태라 접속을 끊습니다: {peer}");
                            return;
                        }
                        if !hub.key_valid(key.id) {
                            log!("방금 철회된 키라 접속을 끊습니다: {peer}");
                            return;
                        }
                        let auth = session::AuthKey { id: key.id, name: key.name.clone() };
                        session::run(ch, peer, (*settings).clone(), &hub, auth);
                    }
                    Err(HandshakeError::AuthFailed) => {
                        hub.event("auth", format!("인증 실패: {} (접속 키 불일치)", peer.ip()));
                        if limiter.lock().unwrap().fail(peer.ip(), Instant::now()) {
                            hub.event(
                                "blocked",
                                "인증 실패가 1분에 20번을 넘어 5분 동안 모든 새 접속을 거부합니다".into(),
                            );
                        }
                    }
                    Err(HandshakeError::Blocked) => match block {
                        // 전체 잠금 중에는 시도마다 기록하지 않는다 (활동 기록이 밀려나지 않도록)
                        security::Block::Global(left) => {
                            log!("전체 잠금 중 접속 거부: {} (남은 시간 {}초)", peer.ip(), left.as_secs())
                        }
                        // 주소별 차단도 차단마다 처음 한 번만 활동 기록에 남긴다
                        _ => {
                            if limiter.lock().unwrap().should_report_ip_block(peer.ip()) {
                                hub.event("blocked", format!("차단 중인 주소의 접속 거부: {} (1분 동안)", peer.ip()))
                            } else {
                                log!("차단 중인 주소의 접속 거부: {}", peer.ip())
                            }
                        }
                    },
                    Err(HandshakeError::VersionMismatch { peer: v }) => {
                        hub.event("version", format!("버전 불일치로 거부: {} (클라이언트 v{v})", peer.ip()))
                    }
                    Err(e) => log!("핸드셰이크 실패: {peer}: {e}"),
                }
            });
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn status(daemon: &str, ip: &str) -> netbird::Status {
            netbird::Status { daemon: daemon.into(), ip: ip.parse().ok(), ..Default::default() }
        }

        #[test]
        fn netbird_listen_address_or_reason() {
            assert_eq!(netbird_listen_ip(Ok(status("Connected", "100.92.10.1"))), Ok("100.92.10.1".parse().unwrap()));
            // 꺼져 있거나 로그인 전이면 주소가 남아 있어도 열지 않고, 이유를 알려 준다
            let why = |d: &str| netbird_listen_ip(Ok(status(d, "100.92.10.1"))).unwrap_err();
            assert!(why("NeedsLogin").contains("로그인이 필요"), "{}", why("NeedsLogin"));
            assert!(why("SessionExpired").contains("로그인이 필요"));
            assert!(why("Idle").contains("꺼져"));
            assert!(why("Connecting").contains("연결 중"));
            assert!(netbird_listen_ip(Ok(status("Connected", ""))).unwrap_err().contains("주소가 없"));
            assert!(netbird_listen_ip(Err(netbird::StatusError::Missing)).unwrap_err().contains("설치"));
        }
    }
}
