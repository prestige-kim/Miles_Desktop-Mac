//! 호스트 보안 설정: 접속 범위(listen), 설정 파일 이전, 접속 허용 목록(allow).
//!
//! 여기 있는 함수는 파일·네트워크를 직접 다루지 않는 것이 많아서 단위 테스트로 확인한다.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use miles_common::DEFAULT_PORT;

/// 설정에 listen 이 없을 때 쓰는 값
pub const DEFAULT_LISTEN: &str = "tailscale:47800";

/// 설정 파일을 한 번 이전했다는 표시 (사용자가 다시 0.0.0.0 으로 바꾸면 경고만 하고 또 바꾸지 않는다)
const MIGRATED_MARK: &str = "# miles-migrated: listen";

/// 설정의 listen 값
#[derive(Debug, PartialEq)]
pub enum Listen {
    /// Tailscale 주소에서만 (주소는 bind 할 때마다 다시 찾는다)
    Tailscale(u16),
    /// 그대로 bind 할 주소
    Addr(String),
}

pub fn parse_listen(s: &str) -> Listen {
    let s = s.trim();
    let (head, port) = match s.rsplit_once(':') {
        Some((h, p)) if p.parse::<u16>().is_ok() => (h, p.parse().unwrap()),
        _ => (s, DEFAULT_PORT),
    };
    if head.eq_ignore_ascii_case("tailscale") {
        Listen::Tailscale(port)
    } else if s.eq_ignore_ascii_case("tailscale") {
        Listen::Tailscale(DEFAULT_PORT)
    } else {
        Listen::Addr(s.to_string())
    }
}

/// 모든 네트워크에서 받는 주소인지 (0.0.0.0, [::])
pub fn is_wildcard(listen: &Listen) -> Option<u16> {
    let Listen::Addr(a) = listen else { return None };
    let (host, port) = a.rsplit_once(':')?;
    let port = port.parse::<u16>().ok()?;
    matches!(host, "0.0.0.0" | "[::]" | "::" | "*").then_some(port)
}

/// `key = value` 줄의 (키, 값). 주석·빈 줄이면 None
fn split_line(line: &str) -> Option<(String, String)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') || t.starts_with(';') {
        return None;
    }
    let (k, v) = t.split_once('=')?;
    let mut v = v.trim();
    if let Some(s) = v.strip_prefix('"') {
        v = s.split('"').next().unwrap_or(s);
    } else if let Some(i) = v.find(" #") {
        v = v[..i].trim();
    }
    Some((k.trim().to_ascii_lowercase(), v.to_string()))
}

/// 설정 파일 이전의 결과
#[derive(Debug, PartialEq)]
pub enum ListenMigration {
    /// 할 일 없음
    None,
    /// 이전했음: (바뀐 설정 텍스트, 예전 값, 새 값)
    Migrated { text: String, old: String, new: String },
    /// 이미 한 번 이전했는데 사용자가 다시 모든 네트워크로 바꿈: 경고만
    WarnOnly { value: String },
}

/// 설정 텍스트의 listen 이 0.0.0.0 이면 tailscale:<포트> 로 바꾼 텍스트를 만든다 (한 번만).
pub fn migrate_listen_text(text: &str) -> ListenMigration {
    let already = text.lines().any(|l| l.trim_start().starts_with(MIGRATED_MARK));
    let mut out = Vec::new();
    let mut found: Option<(String, String)> = None;
    for line in text.lines() {
        if found.is_none() {
            if let Some((k, v)) = split_line(line) {
                if k == "listen" {
                    if let Some(port) = is_wildcard(&parse_listen(&v)) {
                        if already {
                            return ListenMigration::WarnOnly { value: v };
                        }
                        let new = format!("tailscale:{port}");
                        out.push(format!("{MIGRATED_MARK} {v} → {new} (원본: .bak)"));
                        out.push(format!("listen = {new}"));
                        found = Some((v, new));
                        continue;
                    }
                }
            }
        }
        out.push(line.to_string());
    }
    match found {
        Some((old, new)) => {
            let mut text = out.join("\n");
            text.push('\n');
            ListenMigration::Migrated { text, old, new }
        }
        None => ListenMigration::None,
    }
}

/// `<설정 파일>.bak`
pub fn backup_path(config: &Path) -> PathBuf {
    let mut s = config.as_os_str().to_owned();
    s.push(".bak");
    PathBuf::from(s)
}

/// 설정 파일의 listen 을 이전한다. 원본은 .bak 으로 남긴다.
/// 반환: 대시보드 활동 기록에 남길 문장들 (경고)
pub fn migrate_listen_file(config: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(config) else { return Vec::new() };
    match migrate_listen_text(&text) {
        ListenMigration::None => Vec::new(),
        ListenMigration::WarnOnly { value } => vec![format!(
            "보안 경고: listen = {value} 라서 같은 네트워크의 모든 기기가 접속을 시도할 수 있습니다 (tailscale:포트 권장)"
        )],
        ListenMigration::Migrated { text: new_text, old, new } => {
            let bak = backup_path(config);
            if let Err(e) = std::fs::copy(config, &bak) {
                return vec![format!("보안 경고: listen = {old} 인데 백업({})을 만들지 못해 그대로 둡니다: {e}", bak.display())];
            }
            if let Err(e) = crate::security::write_private(config, new_text.as_bytes()) {
                return vec![format!("보안 경고: listen = {old} 을 바꾸지 못했습니다: {e}")];
            }
            vec![format!(
                "보안 경고: listen = {old} (모든 네트워크) 이던 설정을 listen = {new} 로 바꿨습니다. 원본: {}",
                bak.display()
            )]
        }
    }
}

/// 파일 쓰기 (지금은 그대로 쓴다. 권한 강제는 비밀값 보관 항목에서 추가)
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, data)
}

// ---------------------------------------------------------------- 접속 허용 목록

/// Tailscale 의 기기 하나: 이름들(DNS 이름 첫 부분, HostName)과 주소들
#[derive(Debug, Clone, PartialEq)]
pub struct TailPeer {
    pub names: Vec<String>,
    pub ips: Vec<IpAddr>,
}

/// `tailscale status --json` 에서 기기 목록 (자기 자신 포함)
pub fn peers_from_status_json(json: &[u8]) -> Vec<TailPeer> {
    let Ok(j) = serde_json::from_slice::<serde_json::Value>(json) else { return Vec::new() };
    let one = |n: &serde_json::Value| {
        let mut names = Vec::new();
        if let Some(d) = n["DNSName"].as_str().and_then(|d| d.split('.').next()).filter(|d| !d.is_empty()) {
            names.push(d.to_ascii_lowercase());
        }
        if let Some(h) = n["HostName"].as_str().filter(|h| !h.is_empty()) {
            let h = h.to_ascii_lowercase();
            if !names.contains(&h) {
                names.push(h);
            }
        }
        let ips = n["TailscaleIPs"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str()?.parse().ok()).collect())
            .unwrap_or_default();
        TailPeer { names, ips }
    };
    let mut out: Vec<TailPeer> = j["Peer"].as_object().into_iter().flat_map(|m| m.values()).map(one).collect();
    if j["Self"].is_object() {
        out.push(one(&j["Self"]));
    }
    out
}

/// 설정 `allow = 기기이름1, 기기이름2, 100.x.y.z` (비어 있으면 모두 허용)
#[derive(Debug, Default, PartialEq)]
pub struct AllowList {
    names: Vec<String>,
    ips: Vec<IpAddr>,
}

impl AllowList {
    pub fn parse(s: &str) -> AllowList {
        let mut a = AllowList::default();
        for item in s.split([',', ' ']).map(str::trim).filter(|x| !x.is_empty()) {
            match item.parse::<IpAddr>() {
                Ok(ip) => a.ips.push(ip),
                // "mac-air.tail1234.ts.net" 처럼 전체 이름을 써도 첫 부분으로 비교
                Err(_) => a.names.push(item.split('.').next().unwrap_or(item).to_ascii_lowercase()),
            }
        }
        a
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && self.ips.is_empty()
    }

    /// 주소만으로 허용되는지 (이름 조회가 필요 없는 경우)
    pub fn allows_ip(&self, ip: IpAddr) -> bool {
        self.ips.contains(&ip)
    }

    /// 기기 목록을 써서 허용되는지
    pub fn allows(&self, ip: IpAddr, peers: &[TailPeer]) -> bool {
        self.allows_ip(ip)
            || peers.iter().any(|p| p.ips.contains(&ip) && p.names.iter().any(|n| self.names.contains(n)))
    }

    pub fn needs_lookup(&self) -> bool {
        !self.names.is_empty()
    }
}

/// 핸드셰이크 전에 접속한 주소를 허용 목록과 맞춰 보는 문지기.
/// 기기 이름은 Tailscale 에 물어보고 30초 동안 기억한다. 모르는 주소가 와도 5초에 한 번만 다시 묻는다
/// (접속 시도마다 프로세스를 띄우지 않도록).
pub struct AllowGate {
    list: AllowList,
    lookup: Box<dyn Fn() -> Vec<TailPeer> + Send + Sync>,
    cache: Mutex<Option<(Instant, Vec<TailPeer>)>>,
    logged: Mutex<HashMap<IpAddr, Instant>>,
}

const ALLOW_CACHE_TTL: Duration = Duration::from_secs(30);
const ALLOW_MIN_REFRESH: Duration = Duration::from_secs(5);

impl AllowGate {
    pub fn new(list: AllowList, lookup: Box<dyn Fn() -> Vec<TailPeer> + Send + Sync>) -> AllowGate {
        AllowGate { list, lookup, cache: Mutex::new(None), logged: Mutex::new(HashMap::new()) }
    }

    /// Tailscale CLI 로 기기 목록을 얻는 문지기
    pub fn with_tailscale(list: AllowList) -> AllowGate {
        AllowGate::new(
            list,
            Box::new(|| {
                crate::platform::sys::tailscale_command()
                    .and_then(|mut c| c.args(["status", "--json"]).output().ok())
                    .map(|o| peers_from_status_json(&o.stdout))
                    .unwrap_or_default()
            }),
        )
    }

    pub fn active(&self) -> bool {
        !self.list.is_empty()
    }

    pub fn check(&self, ip: IpAddr) -> bool {
        if self.list.is_empty() || self.list.allows_ip(ip) {
            return true;
        }
        if !self.list.needs_lookup() {
            return false;
        }
        let mut c = self.cache.lock().unwrap();
        let age = c.as_ref().map(|(t, _)| t.elapsed());
        let known = c.as_ref().is_some_and(|(_, p)| p.iter().any(|p| p.ips.contains(&ip)));
        let stale = age.is_none_or(|a| a >= ALLOW_CACHE_TTL);
        let may_refresh = age.is_none_or(|a| a >= ALLOW_MIN_REFRESH);
        if stale || (!known && may_refresh) {
            *c = Some((Instant::now(), (self.lookup)()));
        }
        c.as_ref().is_some_and(|(_, peers)| self.list.allows(ip, peers))
    }

    /// 거부를 활동 기록에 남길지 (같은 주소는 1분에 한 번)
    pub fn should_log(&self, ip: IpAddr) -> bool {
        let mut m = self.logged.lock().unwrap();
        m.retain(|_, t| t.elapsed() < Duration::from_secs(60));
        if m.contains_key(&ip) {
            return false;
        }
        m.insert(ip, Instant::now());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listen_values() {
        assert_eq!(parse_listen("tailscale:47800"), Listen::Tailscale(47800));
        assert_eq!(parse_listen("Tailscale:5000"), Listen::Tailscale(5000));
        assert_eq!(parse_listen("tailscale"), Listen::Tailscale(DEFAULT_PORT));
        assert_eq!(parse_listen(DEFAULT_LISTEN), Listen::Tailscale(47800));
        assert_eq!(parse_listen("0.0.0.0:47800"), Listen::Addr("0.0.0.0:47800".into()));
        assert_eq!(parse_listen("[::]:47800"), Listen::Addr("[::]:47800".into()));
    }

    #[test]
    fn wildcard_detection() {
        assert_eq!(is_wildcard(&parse_listen("0.0.0.0:47800")), Some(47800));
        assert_eq!(is_wildcard(&parse_listen("[::]:5000")), Some(5000));
        assert_eq!(is_wildcard(&parse_listen("100.64.1.2:47800")), None);
        assert_eq!(is_wildcard(&parse_listen("tailscale:47800")), None);
    }

    #[test]
    fn migrates_wildcard_once_keeping_port_and_other_lines() {
        let text = "# 설정\nlisten = 0.0.0.0:5000\nkey = \"ABC\"\nlisten_note = x\n";
        let ListenMigration::Migrated { text: out, old, new } = migrate_listen_text(text) else {
            panic!("이전되어야 함")
        };
        assert_eq!((old.as_str(), new.as_str()), ("0.0.0.0:5000", "tailscale:5000"));
        assert!(out.contains("\nlisten = tailscale:5000\n"));
        assert!(out.contains("key = \"ABC\"") && out.contains("listen_note = x"));
        assert!(!out.contains("listen = 0.0.0.0"));
        // 다시 돌려도 바뀌지 않음
        assert_eq!(migrate_listen_text(&out), ListenMigration::None);
        // 사용자가 일부러 다시 0.0.0.0 으로 바꾸면 경고만
        let back = out.replace("listen = tailscale:5000", "listen = 0.0.0.0:5000");
        assert_eq!(migrate_listen_text(&back), ListenMigration::WarnOnly { value: "0.0.0.0:5000".into() });
    }

    #[test]
    fn leaves_safe_or_commented_listen_alone() {
        assert_eq!(migrate_listen_text("listen = tailscale:47800\n"), ListenMigration::None);
        assert_eq!(migrate_listen_text("# listen = 0.0.0.0:47800\n"), ListenMigration::None);
        assert_eq!(migrate_listen_text("key = \"x\"\n"), ListenMigration::None);
    }

    #[test]
    fn migrate_file_writes_backup() {
        let dir = std::env::temp_dir().join(format!("miles-sec-migrate-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let conf = dir.join("host.conf");
        std::fs::write(&conf, "listen = 0.0.0.0:47800\nkey = \"K\"\n").unwrap();
        let msgs = migrate_listen_file(&conf);
        assert_eq!(msgs.len(), 1, "{msgs:?}");
        assert_eq!(std::fs::read_to_string(backup_path(&conf)).unwrap(), "listen = 0.0.0.0:47800\nkey = \"K\"\n");
        assert!(std::fs::read_to_string(&conf).unwrap().contains("listen = tailscale:47800"));
        assert!(migrate_listen_file(&conf).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    const STATUS: &str = r#"{
        "Self": {"DNSName": "mac-pro.tail1234.ts.net.", "HostName": "MacBook-Pro", "TailscaleIPs": ["100.64.0.1", "fd7a:115c:a1e0::1"]},
        "Peer": {
            "nodekey:a": {"DNSName": "mac-air.tail1234.ts.net.", "HostName": "Air", "TailscaleIPs": ["100.64.0.2"]},
            "nodekey:b": {"DNSName": "phone.tail1234.ts.net.", "HostName": "iPhone", "TailscaleIPs": ["100.64.0.3"]}
        }
    }"#;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn status_json_peers() {
        let p = peers_from_status_json(STATUS.as_bytes());
        assert_eq!(p.len(), 3);
        let air = p.iter().find(|x| x.ips.contains(&ip("100.64.0.2"))).unwrap();
        assert_eq!(air.names, vec!["mac-air".to_string(), "air".to_string()]);
        assert!(peers_from_status_json(b"not json").is_empty());
    }

    #[test]
    fn allow_list_by_name_and_ip() {
        let peers = peers_from_status_json(STATUS.as_bytes());
        let a = AllowList::parse("Mac-Air, 100.64.0.9");
        assert!(a.allows(ip("100.64.0.2"), &peers), "이름으로 허용");
        assert!(a.allows(ip("100.64.0.9"), &peers), "주소로 허용 (목록에 없어도)");
        assert!(!a.allows(ip("100.64.0.3"), &peers), "목록에 없는 기기");
        assert!(!a.allows(ip("192.168.0.5"), &peers));
        // 전체 DNS 이름, HostName 도 됨
        assert!(AllowList::parse("mac-air.tail1234.ts.net").allows(ip("100.64.0.2"), &peers));
        assert!(AllowList::parse("iphone").allows(ip("100.64.0.3"), &peers));
        assert!(AllowList::parse("  ").is_empty());
    }

    #[test]
    fn allow_gate_caches_and_limits_lookups() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let gate = AllowGate::new(
            AllowList::parse("mac-air"),
            Box::new(move || {
                c.fetch_add(1, Ordering::SeqCst);
                peers_from_status_json(STATUS.as_bytes())
            }),
        );
        assert!(gate.check(ip("100.64.0.2")));
        assert!(gate.check(ip("100.64.0.2")));
        // 모르는 주소가 계속 와도 5초 안에는 다시 묻지 않는다
        for _ in 0..20 {
            assert!(!gate.check(ip("100.99.0.1")));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(gate.should_log(ip("100.99.0.1")));
        assert!(!gate.should_log(ip("100.99.0.1")), "같은 주소는 1분에 한 번만 기록");

        // 주소만 있는 목록은 조회하지 않는다
        let gate = AllowGate::new(AllowList::parse("100.64.0.2"), Box::new(|| panic!("조회하면 안 됨")));
        assert!(gate.check(ip("100.64.0.2")));
        assert!(!gate.check(ip("100.64.0.3")));
        // 빈 목록 = 모두 허용
        assert!(AllowGate::new(AllowList::default(), Box::new(Vec::new)).check(ip("1.2.3.4")));
    }
}
