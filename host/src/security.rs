//! 호스트 보안 설정: 접속 범위(listen), 설정 파일 이전, 접속 허용 목록(allow), 인증 실패 제한, 접속 키 검사,
//! 비밀값(접속 키) 파일 권한.
//!
//! 여기 있는 함수는 파일·네트워크를 직접 다루지 않는 것이 많아서 단위 테스트로 확인한다.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use miles_common::{netbird, DEFAULT_PORT};

/// 설정에 listen 이 없을 때 쓰는 값
pub const DEFAULT_LISTEN: &str = "netbird:47800";

/// 설정 파일을 한 번 이전했다는 표시 (사용자가 다시 0.0.0.0 으로 바꾸면 경고만 하고 또 바꾸지 않는다)
const MIGRATED_MARK: &str = "# miles-migrated: listen";

/// listen = tailscale:<포트> 를 netbird:<포트> 로 한 번 이전했다는 표시
const NETBIRD_MARK: &str = "# miles-migrated: netbird";

/// 설정의 listen 값
#[derive(Debug, PartialEq)]
pub enum Listen {
    /// NetBird 주소에서만 (주소는 bind 할 때마다 다시 찾는다)
    Netbird(u16),
    /// 그대로 bind 할 주소
    Addr(String),
}

pub fn parse_listen(s: &str) -> Listen {
    let s = s.trim();
    let (head, port) = match s.rsplit_once(':') {
        Some((h, p)) if p.parse::<u16>().is_ok() => (h, p.parse().unwrap()),
        _ => (s, DEFAULT_PORT),
    };
    if head.eq_ignore_ascii_case("netbird") {
        Listen::Netbird(port)
    } else if s.eq_ignore_ascii_case("netbird") {
        Listen::Netbird(DEFAULT_PORT)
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
    /// 이미 netbird 로 이전했는데 사용자가 다시 tailscale 로 바꿈: 지원하지 않는다고 알리기만
    Unsupported { value: String },
}

/// 예전 Tailscale 모드 값이면 포트 (`tailscale`, `tailscale:5000`)
fn tailscale_port(v: &str) -> Option<u16> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("tailscale") {
        return Some(DEFAULT_PORT);
    }
    let (head, port) = v.rsplit_once(':')?;
    head.eq_ignore_ascii_case("tailscale").then(|| port.parse().ok()).flatten()
}

/// 설정 텍스트의 listen 을 netbird:<포트> 로 바꾼 텍스트를 만든다. 각각 한 번만:
/// - 0.0.0.0 (모든 네트워크) → netbird:<포트>
/// - tailscale:<포트> (Tailscale 지원을 없앰) → netbird:<포트>
///
/// 설정 파서는 같은 키가 여러 번 나오면 마지막 줄을 쓰므로 마지막 listen 줄을 본다.
/// `backup` 은 표시 줄에 남길 원본 파일 이름.
pub fn migrate_listen_text(text: &str, backup: &str) -> ListenMigration {
    let has = |mark: &str| text.lines().any(|l| l.trim_start().starts_with(mark));
    let lines: Vec<&str> = text.lines().collect();
    let Some((idx, v)) =
        lines.iter().enumerate().rev().find_map(|(i, l)| split_line(l).filter(|(k, _)| k == "listen").map(|(_, v)| (i, v)))
    else {
        return ListenMigration::None;
    };
    let (mark, port) = if let Some(port) = is_wildcard(&parse_listen(&v)) {
        if has(MIGRATED_MARK) {
            return ListenMigration::WarnOnly { value: v };
        }
        (MIGRATED_MARK, port)
    } else if let Some(port) = tailscale_port(&v) {
        if has(NETBIRD_MARK) {
            return ListenMigration::Unsupported { value: v };
        }
        (NETBIRD_MARK, port)
    } else {
        return ListenMigration::None;
    };
    let new = format!("netbird:{port}");
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 1);
    for (i, line) in lines.iter().enumerate() {
        if i == idx {
            out.push(format!("{mark} {v} → {new} (원본: {backup})"));
            out.push(format!("listen = {new}"));
        } else {
            out.push(line.to_string());
        }
    }
    let mut text = out.join("\n");
    text.push('\n');
    ListenMigration::Migrated { text, old: v, new }
}

/// 백업 파일 자리: `.bak`, `.bak.1` … `.bak.9`. 이전할 때 이미 있는 백업은 덮어쓰지 않고 다음 자리를 쓴다
pub fn backup_paths(config: &Path) -> Vec<PathBuf> {
    (0..10)
        .map(|i| {
            let mut s = config.as_os_str().to_owned();
            s.push(if i == 0 { ".bak".to_string() } else { format!(".bak.{i}") });
            PathBuf::from(s)
        })
        .collect()
}

/// 설정 파일의 listen 을 이전한다. 원본은 비어 있는 백업 자리(.bak …)에 0600 으로 남긴다.
/// 반환: 대시보드 활동 기록에 남길 문장들 (경고)
pub fn migrate_listen_file(config: &Path) -> Vec<String> {
    let Ok(orig) = std::fs::read(config) else { return Vec::new() };
    let text = String::from_utf8_lossy(&orig);
    let Some(bak) = backup_paths(config).into_iter().find(|p| !p.exists()) else {
        return match migrate_listen_text(&text, "") {
            ListenMigration::Migrated { old, .. } => {
                vec![format!("보안 경고: listen = {old} 인데 백업 자리(.bak ~ .bak.9)가 모두 차 있어 그대로 둡니다")]
            }
            m => migration_notes(m),
        };
    };
    let name = bak.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match migrate_listen_text(&text, &name) {
        ListenMigration::Migrated { text: new_text, old, new } => {
            // 백업에도 접속 키가 들어 있으므로 0600
            if let Err(e) = write_private(&bak, &orig) {
                return vec![format!("보안 경고: listen = {old} 인데 백업({})을 만들지 못해 그대로 둡니다: {e}", bak.display())];
            }
            if let Err(e) = write_private(config, new_text.as_bytes()) {
                return vec![format!("보안 경고: listen = {old} 을 바꾸지 못했습니다: {e}")];
            }
            let why = if tailscale_port(&old).is_some() { "Tailscale 은 더 이상 지원하지 않습니다" } else { "모든 네트워크" };
            vec![format!("보안: listen = {old} ({why}) 이던 설정을 listen = {new} 로 바꿨습니다. 원본: {}", bak.display())]
        }
        m => migration_notes(m),
    }
}

fn migration_notes(m: ListenMigration) -> Vec<String> {
    match m {
        ListenMigration::None | ListenMigration::Migrated { .. } => Vec::new(),
        ListenMigration::WarnOnly { value } => vec![format!(
            "보안 경고: listen = {value} 라서 같은 네트워크의 모든 기기가 접속을 시도할 수 있습니다 (netbird:포트 권장)"
        )],
        ListenMigration::Unsupported { value } => vec![format!(
            "listen = {value} 는 더 이상 지원하지 않아 접속을 받을 수 없습니다. listen = netbird:포트 로 바꾸세요"
        )],
    }
}

// ---------------------------------------------------------------- 비밀값 보관

pub use miles_common::private_file::{ensure_private, write_private};

/// 설정 텍스트에서 `key = ...` 줄만 새 키로 바꾼다 (keyframe 같은 다른 항목, 주석은 그대로). 없으면 덧붙인다
pub fn replace_key_line(text: &str, key: &str) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    let mut replaced = false;
    for line in text.lines() {
        let is_key = !replaced && split_line(line).is_some_and(|(k, _)| k == "key");
        if is_key {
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
    out
}

/// 설정 파일의 접속 키를 바꾼다 (파일은 0600)
pub fn write_key(path: &Path, key: &str) -> std::io::Result<()> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    write_private(path, replace_key_line(&text, key).as_bytes())
}

// ---------------------------------------------------------------- 접속 허용 목록

/// NetBird 의 기기 하나: 이름(fqdn 첫 부분, 소문자)과 주소
#[derive(Debug, Clone, PartialEq)]
pub struct NetPeer {
    pub name: String,
    pub ip: IpAddr,
}

/// NetBird 상태에서 기기 목록 (자기 자신 포함, 주소가 없는 기기는 뺌)
pub fn peers_from_status(s: &netbird::Status) -> Vec<NetPeer> {
    let me = s.ip.map(|ip| NetPeer { name: s.name.clone(), ip: IpAddr::V4(ip) });
    s.peers
        .iter()
        .filter_map(|p| Some(NetPeer { name: p.name.clone(), ip: IpAddr::V4(p.ip?) }))
        .chain(me)
        .collect()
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
                // "mac-air.netbird.cloud" 처럼 전체 이름을 써도 첫 부분으로 비교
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
    pub fn allows(&self, ip: IpAddr, peers: &[NetPeer]) -> bool {
        self.allows_ip(ip) || peers.iter().any(|p| p.ip == ip && !p.name.is_empty() && self.names.contains(&p.name))
    }

    pub fn needs_lookup(&self) -> bool {
        !self.names.is_empty()
    }
}

/// 핸드셰이크 전에 접속한 주소를 허용 목록과 맞춰 보는 문지기.
/// 기기 이름은 NetBird 에 물어보고 30초 동안 기억한다. 모르는 주소가 와도 5초에 한 번만 다시 묻는다
/// (접속 시도마다 프로세스를 띄우지 않도록).
pub struct AllowGate {
    list: AllowList,
    lookup: Box<dyn Fn() -> Vec<NetPeer> + Send + Sync>,
    cache: Mutex<Option<(Instant, Vec<NetPeer>)>>,
    logged: Mutex<HashMap<IpAddr, Instant>>,
}

const ALLOW_CACHE_TTL: Duration = Duration::from_secs(30);
const ALLOW_MIN_REFRESH: Duration = Duration::from_secs(5);

impl AllowGate {
    pub fn new(list: AllowList, lookup: Box<dyn Fn() -> Vec<NetPeer> + Send + Sync>) -> AllowGate {
        AllowGate { list, lookup, cache: Mutex::new(None), logged: Mutex::new(HashMap::new()) }
    }

    /// NetBird CLI(`netbird status --json`)로 기기 목록을 얻는 문지기
    pub fn with_netbird(list: AllowList) -> AllowGate {
        AllowGate::new(list, Box::new(|| netbird::status().map(|s| peers_from_status(&s)).unwrap_or_default()))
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
        let known = c.as_ref().is_some_and(|(_, p)| p.iter().any(|p| p.ip == ip));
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

// ---------------------------------------------------------------- 인증 실패 제한

/// 주소별: 5번 연달아 틀리면 1분 차단
const PER_IP_LIMIT: u32 = 5;
const PER_IP_WINDOW: Duration = Duration::from_secs(60);
/// 전체: 1분 동안 20번 넘게 틀리면 5분 동안 모든 새 핸드셰이크 거부 (주소를 바꿔 가며 시도하는 경우)
const GLOBAL_LIMIT: usize = 20;
const GLOBAL_WINDOW: Duration = Duration::from_secs(60);
const GLOBAL_LOCKOUT: Duration = Duration::from_secs(300);

#[derive(Default)]
pub struct Limiter {
    per_ip: HashMap<IpAddr, (u32, Instant)>,
    /// 최근 1분 동안의 실패 시각 (모든 주소)
    recent: std::collections::VecDeque<Instant>,
    locked_until: Option<Instant>,
    /// 차단을 이미 활동 기록에 남긴 주소 (차단이 풀리면 지운다)
    reported: std::collections::HashSet<IpAddr>,
}

/// 핸드셰이크를 막을지
#[derive(Debug, PartialEq)]
pub enum Block {
    No,
    Ip,
    /// 전체 잠금 (남은 시간)
    Global(Duration),
}

impl Limiter {
    pub fn check(&mut self, ip: IpAddr, now: Instant) -> Block {
        if let Some(until) = self.locked_until {
            if now < until {
                return Block::Global(until - now);
            }
            self.locked_until = None;
        }
        match self.per_ip.get(&ip) {
            Some((n, t)) if now.duration_since(*t) < PER_IP_WINDOW => {
                if *n >= PER_IP_LIMIT {
                    Block::Ip
                } else {
                    Block::No
                }
            }
            Some(_) => {
                self.per_ip.remove(&ip);
                self.reported.remove(&ip);
                Block::No
            }
            None => Block::No,
        }
    }

    /// 인증 실패 기록. 이번 실패로 전체 잠금이 시작되면 true
    pub fn fail(&mut self, ip: IpAddr, now: Instant) -> bool {
        // 오래된 기록은 정리 (주소가 계속 바뀌어도 표가 끝없이 커지지 않도록)
        if self.per_ip.len() > 256 {
            self.per_ip.retain(|_, (_, t)| now.duration_since(*t) < PER_IP_WINDOW);
            let per_ip = &self.per_ip;
            self.reported.retain(|ip| per_ip.contains_key(ip));
        }
        let e = self.per_ip.entry(ip).or_insert((0, now));
        e.0 += 1;
        e.1 = now;

        while self.recent.front().is_some_and(|t| now.duration_since(*t) >= GLOBAL_WINDOW) {
            self.recent.pop_front();
        }
        self.recent.push_back(now);
        if self.recent.len() > GLOBAL_LIMIT && self.locked_until.is_none_or(|u| now >= u) {
            self.locked_until = Some(now + GLOBAL_LOCKOUT);
            self.recent.clear();
            return true;
        }
        false
    }

    pub fn success(&mut self, ip: IpAddr) {
        self.per_ip.remove(&ip);
        self.reported.remove(&ip);
    }

    /// 주소별 차단을 활동 기록에 남길지: 차단될 때마다 처음 한 번만 true
    /// (같은 주소가 계속 시도해도 활동 기록이 밀려나지 않도록)
    pub fn should_report_ip_block(&mut self, ip: IpAddr) -> bool {
        self.reported.insert(ip)
    }
}

// ---------------------------------------------------------------- 접속 키 검사

/// 사용자가 직접 정한 키의 최소 길이
pub const MIN_KEY_LEN: usize = 16;

/// 자동 생성 키 형식 `XXXXX-XXXXX-XXXXX-XXXXX` (miles_common::secure::generate_key)
pub fn is_generated_key(k: &str) -> bool {
    const ALPHABET: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let parts: Vec<&str> = k.split('-').collect();
    parts.len() == 4 && parts.iter().all(|p| p.len() == 5 && p.chars().all(|c| ALPHABET.contains(c)))
}

/// 호스트가 이 키로 접속을 받아도 되는지. 안 되면 이유
pub fn check_key(key: &str) -> Result<(), String> {
    let k = key.trim();
    if is_generated_key(k) || k.chars().count() >= MIN_KEY_LEN {
        Ok(())
    } else {
        Err(format!(
            "접속 키가 너무 짧습니다 ({}자, {MIN_KEY_LEN}자 이상 필요). 접속을 받지 않습니다. \
             Miles_Desktop_Host --new-key 로 새 키를 만들거나 설정 파일의 key 를 늘린 뒤 다시 시작하세요.",
            k.chars().count()
        ))
    }
}

// ---------------------------------------------------------------- 접속 키 묶음 (기본 키 + 기기별 키)

/// 기본 키(설정 파일의 key)의 이름
pub const DEFAULT_KEY_NAME: &str = "기본 키";

/// 호스트가 받아들이는 키 하나
#[derive(Clone)]
pub struct ActiveKey {
    /// (이름, 키) 로 정해지는 번호. 같은 키를 다시 읽으면 같은 번호 (세션을 끊지 않도록)
    pub id: u64,
    pub name: String,
    pub psk: [u8; 32],
}

fn key_id(name: &str, key: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (name, key).hash(&mut h);
    h.finish()
}

/// 기기별 키 파일을 읽어 키 묶음을 만든다. 파일이 바뀌었을 때만 다시 읽고, PSK(Argon2, 0.1초 남짓)는 기억해 둔다.
pub struct KeyLoader {
    path: PathBuf,
    default_key: String,
    signature: Option<Option<(std::time::SystemTime, u64)>>,
    psk_cache: HashMap<String, [u8; 32]>,
    derive: fn(&str) -> [u8; 32],
}

/// 다시 읽은 결과
pub struct KeyReload {
    pub keys: Vec<ActiveKey>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// 활동 기록에 남길 문장 (권한 수정, 짧은 키 무시)
    pub notes: Vec<String>,
}

impl KeyLoader {
    pub fn new(path: PathBuf, default_key: &str) -> KeyLoader {
        Self::with_derive(path, default_key, miles_common::secure::derive_psk)
    }

    pub fn with_derive(path: PathBuf, default_key: &str, derive: fn(&str) -> [u8; 32]) -> KeyLoader {
        KeyLoader { path, default_key: default_key.trim().to_string(), signature: None, psk_cache: HashMap::new(), derive }
    }

    fn file_signature(&self) -> Option<(std::time::SystemTime, u64)> {
        std::fs::metadata(&self.path).ok().map(|m| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len()))
    }

    fn psk(&mut self, key: &str) -> [u8; 32] {
        let derive = self.derive;
        *self.psk_cache.entry(key.to_string()).or_insert_with(|| derive(key))
    }

    /// 파일이 바뀌었으면(처음 부를 때 포함) 새 키 묶음. 그대로면 None
    pub fn reload_if_changed(&mut self, previous: &[ActiveKey]) -> Option<KeyReload> {
        let sig = self.file_signature();
        if self.signature == Some(sig) {
            return None;
        }
        self.signature = Some(sig);
        let mut notes = Vec::new();
        if sig.is_some() {
            if let Ok(Some(old)) = ensure_private(&self.path) {
                notes.push(format!("보안: {} 의 권한을 {old:o} 에서 600 으로 고쳤습니다", self.path.display()));
            }
        }
        let mut keys = Vec::new();
        if !self.default_key.is_empty() {
            let k = self.default_key.clone();
            keys.push(ActiveKey { id: key_id(DEFAULT_KEY_NAME, &k), name: DEFAULT_KEY_NAME.into(), psk: self.psk(&k) });
        }
        for dk in miles_common::keyring::load(&self.path) {
            if let Err(e) = check_key(&dk.key) {
                notes.push(format!("기기별 키 '{}' 를 쓰지 않습니다: {e}", dk.name));
                continue;
            }
            let psk = self.psk(&dk.key);
            keys.push(ActiveKey { id: key_id(&dk.name, &dk.key), name: dk.name, psk });
        }
        // 지금 쓰는 키만 기억 (철회한 키의 PSK 를 메모리에 남겨 두지 않는다)
        let live: Vec<[u8; 32]> = keys.iter().map(|k| k.psk).collect();
        self.psk_cache.retain(|_, p| live.contains(p));
        let ids: Vec<u64> = keys.iter().map(|k| k.id).collect();
        let prev_ids: Vec<u64> = previous.iter().map(|k| k.id).collect();
        let added = keys.iter().filter(|k| !prev_ids.contains(&k.id)).map(|k| k.name.clone()).collect();
        let removed = previous.iter().filter(|k| !ids.contains(&k.id)).map(|k| k.name.clone()).collect();
        Some(KeyReload { keys, added, removed, notes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listen_values() {
        assert_eq!(parse_listen("netbird:47800"), Listen::Netbird(47800));
        assert_eq!(parse_listen("NetBird:5000"), Listen::Netbird(5000));
        assert_eq!(parse_listen("netbird"), Listen::Netbird(DEFAULT_PORT));
        assert_eq!(parse_listen(DEFAULT_LISTEN), Listen::Netbird(47800));
        assert_eq!(parse_listen("0.0.0.0:47800"), Listen::Addr("0.0.0.0:47800".into()));
        assert_eq!(parse_listen("[::]:47800"), Listen::Addr("[::]:47800".into()));
    }

    #[test]
    fn wildcard_detection() {
        assert_eq!(is_wildcard(&parse_listen("0.0.0.0:47800")), Some(47800));
        assert_eq!(is_wildcard(&parse_listen("[::]:5000")), Some(5000));
        assert_eq!(is_wildcard(&parse_listen("100.64.1.2:47800")), None);
        assert_eq!(is_wildcard(&parse_listen("netbird:47800")), None);
    }

    /// `<설정 파일>.bak`
    fn backup_path(config: &Path) -> PathBuf {
        backup_paths(config).swap_remove(0)
    }

    fn migrate(text: &str) -> ListenMigration {
        migrate_listen_text(text, "host.conf.bak")
    }

    #[test]
    fn migrates_wildcard_once_keeping_port_and_other_lines() {
        let text = "# 설정\nlisten = 0.0.0.0:5000\nkey = \"ABC\"\nlisten_note = x\n";
        let ListenMigration::Migrated { text: out, old, new } = migrate(text) else { panic!("이전되어야 함") };
        assert_eq!((old.as_str(), new.as_str()), ("0.0.0.0:5000", "netbird:5000"));
        assert!(out.contains("\nlisten = netbird:5000\n"));
        assert!(out.contains("key = \"ABC\"") && out.contains("listen_note = x"));
        assert!(!out.contains("listen = 0.0.0.0"));
        assert!(out.contains("(원본: host.conf.bak)"));
        // 다시 돌려도 바뀌지 않음
        assert_eq!(migrate(&out), ListenMigration::None);
        // 사용자가 일부러 다시 0.0.0.0 으로 바꾸면 경고만
        let back = out.replace("listen = netbird:5000", "listen = 0.0.0.0:5000");
        assert_eq!(migrate(&back), ListenMigration::WarnOnly { value: "0.0.0.0:5000".into() });
    }

    #[test]
    fn migrates_tailscale_once() {
        let text = "# 접속을 받을 주소\nlisten = tailscale:47800\nallow = mac-air\nkey = \"ABC\"\n";
        let ListenMigration::Migrated { text: out, old, new } = migrate(text) else { panic!("이전되어야 함") };
        assert_eq!((old.as_str(), new.as_str()), ("tailscale:47800", "netbird:47800"));
        assert_eq!(
            out,
            "# 접속을 받을 주소\n# miles-migrated: netbird tailscale:47800 → netbird:47800 (원본: host.conf.bak)\n\
             listen = netbird:47800\nallow = mac-air\nkey = \"ABC\"\n"
        );
        assert_eq!(migrate(&out), ListenMigration::None, "두 번 옮기지 않음");
        // 이전한 뒤 사용자가 다시 tailscale 로 적으면 바꾸지 않고 알리기만
        let back = out.replace("listen = netbird:47800", "listen = Tailscale:5000");
        assert_eq!(migrate(&back), ListenMigration::Unsupported { value: "Tailscale:5000".into() });
        // 포트 없는 값, 다른 포트
        assert!(matches!(migrate("listen = tailscale\n"), ListenMigration::Migrated { new, .. } if new == "netbird:47800"));
        assert!(matches!(migrate("listen = tailscale:5000\n"), ListenMigration::Migrated { new, .. } if new == "netbird:5000"));
        // 0.0.0.0 을 이전했던 설정(표시 줄 있음)도 tailscale 은 따로 한 번 이전
        let old = "# miles-migrated: listen 0.0.0.0:47800 → tailscale:47800 (원본: .bak)\nlisten = tailscale:47800\n";
        assert!(matches!(migrate(old), ListenMigration::Migrated { new, .. } if new == "netbird:47800"));
    }

    #[test]
    fn uses_the_last_listen_line() {
        // 설정 파서는 마지막 줄을 쓴다: 앞 줄이 아니라 실제로 쓰이는 줄을 바꾼다
        let ListenMigration::Migrated { text: out, old, .. } = migrate("listen = netbird:1\nlisten = tailscale:2\n") else {
            panic!("이전되어야 함")
        };
        assert_eq!(old, "tailscale:2");
        assert!(out.starts_with("listen = netbird:1\n") && out.ends_with("listen = netbird:2\n"), "{out}");
        assert_eq!(migrate("listen = tailscale:2\nlisten = netbird:1\n"), ListenMigration::None);
    }

    #[test]
    fn leaves_safe_or_commented_listen_alone() {
        assert_eq!(migrate("listen = netbird:47800\n"), ListenMigration::None);
        assert_eq!(migrate("listen = 100.92.10.1:47800\n"), ListenMigration::None);
        assert_eq!(migrate("# listen = 0.0.0.0:47800\n"), ListenMigration::None);
        assert_eq!(migrate("# listen = tailscale:47800\n"), ListenMigration::None);
        assert_eq!(migrate("key = \"x\"\n"), ListenMigration::None);
    }

    #[test]
    fn migrate_file_writes_backup() {
        let dir = tmp_dir("migrate");
        let conf = dir.join("host.conf");
        std::fs::write(&conf, "listen = 0.0.0.0:47800\nkey = \"K\"\n").unwrap();
        let msgs = migrate_listen_file(&conf);
        assert_eq!(msgs.len(), 1, "{msgs:?}");
        assert_eq!(std::fs::read_to_string(backup_path(&conf)).unwrap(), "listen = 0.0.0.0:47800\nkey = \"K\"\n");
        assert!(std::fs::read_to_string(&conf).unwrap().contains("listen = netbird:47800"));
        assert!(migrate_listen_file(&conf).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_tailscale_file_keeps_existing_backup() {
        let dir = tmp_dir("migrate-ts");
        let conf = dir.join("host.conf");
        let orig = "listen = tailscale:47800\nkey = \"K\"\n";
        std::fs::write(&conf, orig).unwrap();
        // 0.0.0.0 이전 때 남은 백업이 이미 있음: 덮어쓰지 않는다
        std::fs::write(backup_path(&conf), "listen = 0.0.0.0:47800\n").unwrap();
        let msgs = migrate_listen_file(&conf);
        assert_eq!(msgs.len(), 1, "{msgs:?}");
        assert!(msgs[0].contains("Tailscale") && msgs[0].contains("host.conf.bak.1"), "{msgs:?}");
        assert_eq!(std::fs::read_to_string(backup_path(&conf)).unwrap(), "listen = 0.0.0.0:47800\n");
        let bak1 = dir.join("host.conf.bak.1");
        assert_eq!(std::fs::read_to_string(&bak1).unwrap(), orig);
        assert_eq!(mode(&bak1), 0o600, "백업에도 키가 있으므로 0600");
        let now = std::fs::read_to_string(&conf).unwrap();
        assert!(now.contains("\nlisten = netbird:47800\n") && now.contains("(원본: host.conf.bak.1)"), "{now}");
        assert_eq!(mode(&conf), 0o600);
        // 두 번째 시작: 아무것도 하지 않음
        assert!(migrate_listen_file(&conf).is_empty());
        assert!(!dir.join("host.conf.bak.2").exists());
        // 사용자가 다시 tailscale 로 바꾸면 알리기만 하고 파일은 그대로
        let back = now.replace("listen = netbird:47800", "listen = tailscale:47800");
        std::fs::write(&conf, &back).unwrap();
        let msgs = migrate_listen_file(&conf);
        assert!(msgs.len() == 1 && msgs[0].contains("지원하지 않아"), "{msgs:?}");
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), back);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// common 의 NetBird 고정 데이터: mac-pro(자신) 100.92.10.1, mac-air .2, iphone .3, lab-server .4
    const STATUS: &str = include_str!("../../common/src/testdata/netbird-status.json");

    fn peers() -> Vec<NetPeer> {
        peers_from_status(&netbird::Status::parse(STATUS.as_bytes()).unwrap())
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn netbird_peers_include_self() {
        let p = peers();
        assert_eq!(p.len(), 4);
        assert!(p.contains(&NetPeer { name: "mac-air".into(), ip: ip("100.92.10.2") }));
        assert!(p.contains(&NetPeer { name: "mac-pro".into(), ip: ip("100.92.10.1") }), "자기 자신");
        assert!(peers_from_status(&netbird::Status::default()).is_empty());
    }

    #[test]
    fn allow_list_by_name_and_ip() {
        let peers = peers();
        let a = AllowList::parse("Mac-Air, 100.92.10.9");
        assert!(a.allows(ip("100.92.10.2"), &peers), "이름으로 허용");
        assert!(a.allows(ip("100.92.10.9"), &peers), "주소로 허용 (목록에 없어도)");
        assert!(!a.allows(ip("100.92.10.3"), &peers), "목록에 없는 기기");
        assert!(!a.allows(ip("192.168.0.5"), &peers));
        // 전체 fqdn 도 됨
        assert!(AllowList::parse("mac-air.netbird.cloud").allows(ip("100.92.10.2"), &peers));
        assert!(AllowList::parse("iphone").allows(ip("100.92.10.3"), &peers));
        // 이름이 같아도 주소가 다르면 거부 (NetBird 밖에서 온 주소)
        assert!(!AllowList::parse("mac-air").allows(ip("192.168.0.2"), &peers));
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
                peers()
            }),
        );
        assert!(gate.check(ip("100.92.10.2")));
        assert!(gate.check(ip("100.92.10.2")));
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

    #[test]
    fn per_ip_limit() {
        let mut l = Limiter::default();
        let t0 = Instant::now();
        let a = ip("100.64.0.5");
        for i in 0..5 {
            assert_eq!(l.check(a, t0), Block::No, "{i}번째 시도 전");
            l.fail(a, t0);
        }
        assert_eq!(l.check(a, t0), Block::Ip);
        assert_eq!(l.check(ip("100.64.0.6"), t0), Block::No, "다른 주소는 영향 없음");
        assert_eq!(l.check(a, t0 + Duration::from_secs(61)), Block::No, "1분 뒤 풀림");
    }

    #[test]
    fn ip_block_is_reported_once_per_block() {
        let mut l = Limiter::default();
        let t0 = Instant::now();
        let a = ip("100.64.0.5");
        for _ in 0..5 {
            l.fail(a, t0);
        }
        assert_eq!(l.check(a, t0), Block::Ip);
        assert!(l.should_report_ip_block(a), "첫 거부는 기록");
        for _ in 0..10 {
            assert_eq!(l.check(a, t0), Block::Ip);
            assert!(!l.should_report_ip_block(a), "같은 차단 동안 다시 기록하지 않음");
        }
        assert!(l.should_report_ip_block(ip("100.64.0.6")), "다른 주소는 따로 기록");
        // 차단이 풀린 뒤 다시 막히면 다시 한 번 기록
        let t1 = t0 + Duration::from_secs(61);
        assert_eq!(l.check(a, t1), Block::No);
        for _ in 0..5 {
            l.fail(a, t1);
        }
        assert_eq!(l.check(a, t1), Block::Ip);
        assert!(l.should_report_ip_block(a));
    }

    #[test]
    fn global_lockout_after_20_failures_in_a_minute() {
        let mut l = Limiter::default();
        let t0 = Instant::now();
        // 주소를 바꿔 가며 20번: 아직 잠기지 않음
        for i in 0..20u8 {
            assert!(!l.fail(ip(&format!("100.64.1.{i}")), t0 + Duration::from_secs(i as u64)));
        }
        assert_eq!(l.check(ip("100.64.9.9"), t0 + Duration::from_secs(20)), Block::No);
        // 21번째에 전체 잠금
        assert!(l.fail(ip("100.64.1.200"), t0 + Duration::from_secs(21)));
        let t = t0 + Duration::from_secs(22);
        assert!(matches!(l.check(ip("100.64.9.9"), t), Block::Global(_)), "처음 보는 주소도 거부");
        assert!(matches!(l.check(ip("100.64.9.9"), t0 + Duration::from_secs(21 + 299)), Block::Global(_)));
        assert_eq!(l.check(ip("100.64.9.9"), t0 + Duration::from_secs(21 + 300)), Block::No, "5분 뒤 풀림");
    }

    #[test]
    fn slow_failures_do_not_lock_globally() {
        let mut l = Limiter::default();
        let t0 = Instant::now();
        // 1분에 20번을 넘지 않으면 (4초 간격) 잠기지 않는다
        for i in 0..60u64 {
            assert!(!l.fail(ip(&format!("100.64.2.{}", i % 250)), t0 + Duration::from_secs(i * 4)));
        }
    }

    #[test]
    fn key_rules() {
        assert!(check_key(&miles_common::secure::generate_key()).is_ok());
        assert!(check_key("ABCDE-FGHJK-LMNPQ-RSTUV").is_ok());
        assert!(check_key("correct-horse-battery").is_ok(), "직접 정한 16자 이상");
        assert!(check_key("short-key-12").is_err());
        assert!(check_key("  fifteen-chars!! ").is_err(), "앞뒤 공백은 세지 않음 (15자)");
        assert!(check_key(" sixteen-chars!!! ").is_ok(), "16자는 허용");
        assert!(check_key("한글로된아주긴접속키입니다열여섯").is_ok(), "바이트가 아니라 글자 수로 센다 (16자)");
        assert!(check_key("한글로된긴접속키입니다열다섯").is_err(), "16자 미만 (14자)");
        assert!(!is_generated_key("ABCDE-FGHJK-LMNPQ-RSTU0"), "0 은 생성 문자에 없음");
    }

    fn mode(p: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("miles-sec-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn write_private_is_0600_even_over_a_wide_file() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp_dir("perm");
        let p = d.join("host.conf");
        write_private(&p, b"key = \"A\"\n").unwrap();
        assert_eq!(mode(&p), 0o600);
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&p, b"key = \"B\"\n").unwrap();
        assert_eq!(mode(&p), 0o600);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "key = \"B\"\n");
        assert!(!d.join("host.conf.tmp").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn ensure_private_fixes_wide_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp_dir("ensure");
        let p = d.join("host.conf");
        std::fs::write(&p, "x").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(ensure_private(&p).unwrap(), Some(0o644));
        assert_eq!(mode(&p), 0o600);
        assert_eq!(ensure_private(&p).unwrap(), None, "이미 0600 이면 그대로");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o400)).unwrap();
        assert_eq!(ensure_private(&p).unwrap(), None, "더 좁은 권한은 건드리지 않음");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn replace_key_line_touches_only_key() {
        let text = "# key = \"old-comment\"\nkeyframe_interval = 120\nkey_hint = x\n  KEY = \"OLD\" # 주석\nlisten = netbird:47800\n";
        let out = replace_key_line(text, "NEW");
        assert_eq!(
            out,
            "# key = \"old-comment\"\nkeyframe_interval = 120\nkey_hint = x\nkey = \"NEW\"\nlisten = netbird:47800\n"
        );
        // key 줄이 없으면 덧붙인다
        assert_eq!(replace_key_line("keyframe = 1\n", "N"), "keyframe = 1\nkey = \"N\"\n");
    }

    #[test]
    fn write_key_and_backup_are_private() {
        let d = tmp_dir("wkey");
        let p = d.join("host.conf");
        std::fs::write(&p, "listen = 0.0.0.0:47800\nkey = \"K\"\n").unwrap();
        write_key(&p, "NEW-KEY").unwrap();
        assert_eq!(mode(&p), 0o600);
        assert!(std::fs::read_to_string(&p).unwrap().contains("key = \"NEW-KEY\""));
        migrate_listen_file(&p);
        assert_eq!(mode(&backup_path(&p)), 0o600, ".bak 에도 키가 있으므로 0600");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn fake_derive(k: &str) -> [u8; 32] {
        let mut out = [0u8; 32];
        for (i, b) in k.bytes().enumerate() {
            out[i % 32] ^= b.wrapping_add(i as u8);
        }
        out
    }

    #[test]
    fn key_loader_tracks_added_and_revoked_keys() {
        let d = tmp_dir("keys");
        let p = d.join(miles_common::keyring::FILE_NAME);
        let mut l = KeyLoader::with_derive(p.clone(), "AAAAA-BBBBB-CCCCC-DDDDD", fake_derive);

        // 파일이 없으면 기본 키만
        let r = l.reload_if_changed(&[]).unwrap();
        assert_eq!(r.keys.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), vec![DEFAULT_KEY_NAME]);
        let mut cur = r.keys;
        assert!(l.reload_if_changed(&cur).is_none(), "바뀐 게 없으면 None");

        let air = miles_common::keyring::add(&p, "mac-air").unwrap();
        miles_common::keyring::add(&p, "phone").unwrap();
        std::fs::write(&p, std::fs::read_to_string(&p).unwrap() + "short = \"abc\"\n").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        let r = l.reload_if_changed(&cur).unwrap();
        assert_eq!(r.added, vec!["mac-air".to_string(), "phone".to_string()]);
        assert!(r.removed.is_empty());
        assert!(r.notes.iter().any(|n| n.contains("'short'")), "짧은 키는 건너뛰고 알림: {:?}", r.notes);
        assert!(r.notes.iter().any(|n| n.contains("600")), "직접 쓴 파일의 권한도 고침: {:?}", r.notes);
        let air_id = r.keys.iter().find(|k| k.name == "mac-air").unwrap().id;
        assert_eq!(r.keys.iter().find(|k| k.name == "mac-air").unwrap().psk, fake_derive(&air.key));
        cur = r.keys;

        miles_common::keyring::revoke(&p, "mac-air").unwrap();
        let r = l.reload_if_changed(&cur).unwrap();
        assert_eq!(r.removed, vec!["mac-air".to_string()]);
        assert!(r.keys.iter().all(|k| k.id != air_id));
        assert_eq!(r.keys.len(), 2, "기본 키 + phone");
        let _ = std::fs::remove_dir_all(&d);
    }
}
