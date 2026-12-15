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
mod platform;
mod session;
mod types;

fn main() {
    app::main();
}

mod app {
    use std::collections::HashMap;
    use std::io::ErrorKind;
    use std::net::{IpAddr, TcpListener, UdpSocket};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use miles_common::config::Config;
    use miles_common::log;
    use miles_common::secure::{self, HandshakeError};

    use crate::encoder::{EncodeSettings, RcMode};
    use crate::hub::{self, Hub};
    use crate::platform::sys;
    use crate::session::{self, Downscale, HostSettings};

    const DEFAULT_CONFIG: &str = r#"# Miles Desktop 호스트 설정
# 수정 후 호스트를 다시 시작하면 적용됩니다.

# 접속을 받을 주소:포트
#   tailscale:47800  Tailscale 주소(100.x.y.z)에서만 받기 (권장. Tailscale 이 켜질 때까지 기다림)
#   0.0.0.0:47800    모든 네트워크 (같은 공유기의 다른 기기도 접속 시도 가능)
listen = tailscale:47800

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

    /// Tailscale 이 이 Mac 에 준 IPv4 주소 (100.64.0.0/10). Tailscale 이 꺼져 있으면 None.
    /// Tailscale 의 MagicDNS 주소로 가는 경로의 출발 주소를 보고, 안 되면 `tailscale ip -4` 를 쓴다.
    fn tailscale_ip() -> Option<IpAddr> {
        fn cgnat(ip: &IpAddr) -> bool {
            matches!(ip, IpAddr::V4(v) if v.octets()[0] == 100 && (v.octets()[1] & 0xC0) == 64)
        }
        if let Some(ip) = route_ip("100.100.100.100:53").filter(cgnat) {
            return Some(ip);
        }
        let out = sys::tailscale_command()?.args(["ip", "-4"]).output().ok()?;
        String::from_utf8_lossy(&out.stdout).lines().find_map(|l| l.trim().parse::<IpAddr>().ok()).filter(cgnat)
    }

    /// 설정의 listen 값
    #[derive(Debug, PartialEq)]
    enum Listen {
        /// Tailscale 주소에서만 (주소는 bind 할 때마다 다시 찾는다)
        Tailscale(u16),
        /// 그대로 bind 할 주소
        Addr(String),
    }

    fn parse_listen(s: &str) -> Listen {
        let s = s.trim();
        let (head, port) = match s.rsplit_once(':') {
            Some((h, p)) if p.parse::<u16>().is_ok() => (h, p.parse().unwrap()),
            _ => (s, miles_common::DEFAULT_PORT),
        };
        if head.eq_ignore_ascii_case("tailscale") {
            Listen::Tailscale(port)
        } else if s.eq_ignore_ascii_case("tailscale") {
            Listen::Tailscale(miles_common::DEFAULT_PORT)
        } else {
            Listen::Addr(s.to_string())
        }
    }

    fn write_key(path: &Path, key: &str) -> std::io::Result<()> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let mut out = String::new();
        let mut replaced = false;
        for line in text.lines() {
            if line.trim_start().starts_with("key") && line.contains('=') && !replaced {
                out.push_str(&format!("key = \"{key}\"\n"));
                replaced = true;
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
        if !replaced {
            out.push_str(&format!("key = \"{key}\"\n"));
        }
        std::fs::write(path, out)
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

    struct Limiter {
        map: HashMap<IpAddr, (u32, Instant)>,
    }

    impl Limiter {
        fn blocked(&mut self, ip: IpAddr) -> bool {
            match self.map.get(&ip) {
                Some((n, t)) if *n >= 5 && t.elapsed() < Duration::from_secs(60) => true,
                Some((_, t)) if t.elapsed() >= Duration::from_secs(60) => {
                    self.map.remove(&ip);
                    false
                }
                _ => false,
            }
        }
        fn fail(&mut self, ip: IpAddr) {
            // 오래된 기록은 정리 (주소가 계속 바뀌어도 표가 끝없이 커지지 않도록)
            if self.map.len() > 256 {
                self.map.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(60));
            }
            let e = self.map.entry(ip).or_insert((0, Instant::now()));
            e.0 += 1;
            e.1 = Instant::now();
        }
        fn success(&mut self, ip: IpAddr) {
            self.map.remove(&ip);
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
            if let Err(e) = std::fs::write(&config_path, text) {
                eprintln!("설정 파일을 만들 수 없습니다 ({}): {e}", config_path.display());
                std::process::exit(1);
            }
            println!("새 설정 파일을 만들었습니다: {}", config_path.display());
        }
        if args.iter().any(|a| a == "--new-key") {
            let key = secure::generate_key();
            match write_key(&config_path, &key) {
                Ok(()) => println!("새 접속 키: {key}\n(클라이언트 설정의 key 도 바꿔주세요)"),
                Err(e) => eprintln!("키 저장 실패: {e}"),
            }
            return;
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
        };

        let key = match cfg.str("key") {
            Some(k) if !k.trim().is_empty() => k.to_string(),
            _ => {
                eprintln!("설정 파일에 key 가 없습니다. Miles_Desktop_Host --new-key 로 만드세요.");
                std::process::exit(1);
            }
        };
        if key.trim().len() < 12 {
            println!("⚠ 접속 키가 짧습니다 ({}자). 인터넷에 노출된다면 16자 이상을 권장합니다.", key.trim().len());
        }
        let psk = secure::derive_psk(&key);

        // always(기본): 공유가 켜져 있는 동안 잠자기 방지 / session: 접속 중에만
        let keep_awake_always = !cfg.string_or("keep_awake", "always").eq_ignore_ascii_case("session");
        let mut listen = parse_listen(&cfg.string_or("listen", "0.0.0.0:47800"));
        if let Some(p) = args.iter().position(|a| a == "--port").and_then(|i| args.get(i + 1)).and_then(|p| p.parse::<u16>().ok()) {
            listen = match listen {
                Listen::Tailscale(_) => Listen::Tailscale(p),
                Listen::Addr(_) => Listen::Addr(format!("0.0.0.0:{p}")),
            };
        }
        if state_dir_override().is_none() && sys::already_running() {
            eprintln!("Miles Desktop 호스트가 이미 실행 중입니다. (켜기/끄기는 Miles Desktop 대시보드에서)");
            std::process::exit(1);
        }
        let flag = Arc::new(disabled_flag());
        let port = match &listen {
            Listen::Tailscale(p) => *p,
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
        if let Some(ip) = route_ip("100.100.100.100:53").filter(|ip| ip.to_string().starts_with("100.")) {
            println!(" Tailscale : {ip}:{port}");
        }
        match &listen {
            Listen::Tailscale(_) => println!(" 수신 범위 : Tailscale 주소에서만"),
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
        println!(" 켜기/끄기 : 'Miles Desktop' 대시보드");
        println!(" 꺼짐 표시 : {}", flag.display());
        println!("──────────────────────────────────────────────");

        let settings = Arc::new(settings);
        let psk = Arc::new(psk);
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
        let limiter = Arc::new(Mutex::new(Limiter { map: HashMap::new() }));

        // 접속 대기 루프. '꺼짐' 표시 파일을 주기적으로 확인해서
        // 꺼지면 포트를 닫고 현재 연결을 끊으며, 다시 켜지면 포트를 연다.
        let mut listener: Option<TcpListener> = None;
        let mut disabled: Option<bool> = None;
        let mut last_check = Instant::now() - Duration::from_secs(1);
        let mut bind_error_logged = false;
        let mut awake: Option<sys::IdleSleepGuard> = None;
        // Tailscale 모드: 지금 bind 한 주소, 마지막으로 주소를 다시 확인한 시각
        let mut bound_ip: Option<IpAddr> = None;
        let mut last_ip_check = Instant::now();
        loop {
            if last_check.elapsed() >= Duration::from_millis(400) {
                last_check = Instant::now();
                let now = flag.exists();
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
            // Tailscale 주소가 바뀌었으면(다시 로그인 등) 새 주소로 다시 연다
            if let (Listen::Tailscale(_), Some(_)) = (&listen, listener.as_ref()) {
                if last_ip_check.elapsed() >= Duration::from_secs(10) {
                    last_ip_check = Instant::now();
                    let now_ip = tailscale_ip();
                    if now_ip.is_some() && now_ip != bound_ip {
                        hub.event("on", format!("Tailscale 주소가 바뀌어 다시 엽니다: {:?} → {:?}", bound_ip, now_ip));
                        listener = None;
                    }
                }
            }
            let Some(l) = listener.as_ref() else {
                let addr = match &listen {
                    Listen::Addr(a) => Ok(a.clone()),
                    Listen::Tailscale(p) => tailscale_ip().map(|ip| format!("{ip}:{p}")).ok_or_else(|| {
                        std::io::Error::new(ErrorKind::AddrNotAvailable, "Tailscale 주소가 없습니다 (Tailscale 이 켜져 있는지 확인)")
                    }),
                };
                let shown = addr.as_ref().cloned().unwrap_or_else(|_| format!("tailscale:{port}"));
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
            let psk = psk.clone();
            let hub = hub.clone();
            let limiter = limiter.clone();
            std::thread::spawn(move || {
                let _slot = slot;
                let blocked = limiter.lock().unwrap().blocked(peer.ip());
                match secure::host_handshake(stream, &psk, blocked) {
                    Ok(ch) => {
                        limiter.lock().unwrap().success(peer.ip());
                        if hub.disabled.load(Ordering::SeqCst) {
                            log!("꺼짐 상태라 접속을 끊습니다: {peer}");
                            return;
                        }
                        session::run(ch, peer, (*settings).clone(), &hub);
                    }
                    Err(HandshakeError::AuthFailed) => {
                        hub.event("auth", format!("인증 실패: {} (접속 키 불일치)", peer.ip()));
                        limiter.lock().unwrap().fail(peer.ip());
                    }
                    Err(HandshakeError::Blocked) => {
                        hub.event("blocked", format!("차단 중인 주소의 접속 거부: {}", peer.ip()))
                    }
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

        #[test]
        fn listen_values() {
            assert_eq!(parse_listen("tailscale:47800"), Listen::Tailscale(47800));
            assert_eq!(parse_listen("Tailscale:5000"), Listen::Tailscale(5000));
            assert_eq!(parse_listen("tailscale"), Listen::Tailscale(miles_common::DEFAULT_PORT));
            assert_eq!(parse_listen("0.0.0.0:47800"), Listen::Addr("0.0.0.0:47800".into()));
            assert_eq!(parse_listen("100.64.1.2:47800"), Listen::Addr("100.64.1.2:47800".into()));
            assert_eq!(parse_listen("[::]:47800"), Listen::Addr("[::]:47800".into()));
        }
    }
}
