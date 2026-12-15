//! NetBird CLI: 실행 파일 찾기와 `netbird status --json` 해석.
//!
//! 호스트(접속 받을 주소, 허용 목록, 활동 기록의 기기 이름)와 대시보드(다른 기기 목록)가 같이 쓴다.
//! JSON 필드는 NetBird `client/status/status.go` 의 `OutputOverview` 를 따른다.

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::process::Command;

/// CLI 를 찾는 순서: 공식 설치 파일(.pkg)의 앱 안 실행 파일, 그 앱이 만드는 심볼릭 링크, Homebrew
pub const CLI_PATHS: [&str; 4] = [
    "/Applications/NetBird.app/Contents/MacOS/netbird",
    "/usr/local/bin/netbird",
    "/opt/homebrew/bin/netbird",
    "/opt/homebrew/opt/netbird/bin/netbird",
];

/// NetBird CLI. 설치되어 있지 않으면 None
pub fn command() -> Option<Command> {
    CLI_PATHS.iter().map(Path::new).find(|p| p.exists()).map(Command::new)
}

/// NetBird 의 기기 하나 (다른 기기)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Peer {
    /// fqdn 의 첫 부분, 소문자 (`mac-air.netbird.cloud` → `mac-air`). 대시보드에 보이는 DNS 이름
    pub name: String,
    pub fqdn: String,
    pub ip: Option<Ipv4Addr>,
    /// NetBird 가 이 기기와 터널을 맺었는지 (`status` = Connected)
    pub connected: bool,
    /// `P2P` | `Relayed` | `-`
    pub connection_type: String,
    pub relay_address: String,
    /// 마지막으로 연결 상태가 바뀐 시각 (RFC 3339)
    pub last_status_update: String,
}

/// `netbird status --json` 의 필요한 부분
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Status {
    /// `Connected` | `Connecting` | `Idle` | `NeedsLogin` | `LoginFailed` | `SessionExpired`.
    /// 이 필드가 없는 예전 CLI 면 빈 문자열
    pub daemon: String,
    /// 이 Mac 의 NetBird 주소 (`netbirdIp` 의 `/16` 은 뗌)
    pub ip: Option<Ipv4Addr>,
    pub fqdn: String,
    pub name: String,
    /// 지연 연결 모드: 켜져 있으면 쓰지 않는 기기는 접속 중이어도 Idle 로 보인다
    pub lazy_connection: bool,
    pub peers: Vec<Peer>,
}

/// `100.92.1.2/16` → 100.92.1.2
fn ipv4(s: &str) -> Option<Ipv4Addr> {
    s.split('/').next()?.trim().parse().ok()
}

/// fqdn 의 첫 부분, 소문자
pub fn short_name(fqdn: &str) -> String {
    fqdn.split('.').next().unwrap_or("").to_ascii_lowercase()
}

impl Status {
    pub fn parse(json: &[u8]) -> Option<Status> {
        let j: serde_json::Value = serde_json::from_slice(json).ok()?;
        if !j.is_object() {
            return None;
        }
        let s = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
        let peers = j["peers"]["details"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|p| Peer {
                        name: short_name(p["fqdn"].as_str().unwrap_or("")),
                        fqdn: s(&p["fqdn"]),
                        ip: ipv4(p["netbirdIp"].as_str().unwrap_or("")),
                        connected: p["status"].as_str() == Some("Connected"),
                        connection_type: s(&p["connectionType"]),
                        relay_address: s(&p["relayAddress"]),
                        last_status_update: s(&p["lastStatusUpdate"]),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Status {
            daemon: s(&j["daemonStatus"]),
            ip: ipv4(j["netbirdIp"].as_str().unwrap_or("")),
            fqdn: s(&j["fqdn"]),
            name: short_name(j["fqdn"].as_str().unwrap_or("")),
            lazy_connection: j["lazyConnectionEnabled"].as_bool().unwrap_or(false),
            peers,
        })
    }

    /// NetBird 가 켜져서 망에 붙어 있는지 (예전 CLI 는 daemonStatus 가 없어서 주소가 있으면 켜진 것으로 본다)
    pub fn is_up(&self) -> bool {
        match self.daemon.as_str() {
            "" => self.ip.is_some(),
            d => d == "Connected",
        }
    }

    /// 접속을 받을 이 Mac 의 NetBird 주소. 꺼져 있거나 로그인 전이면 None
    pub fn listen_ip(&self) -> Option<IpAddr> {
        self.ip.filter(|_| self.is_up()).map(IpAddr::V4)
    }

    /// 주소 → 기기 이름 (이 Mac 포함)
    pub fn name_of(&self, ip: IpAddr) -> Option<&str> {
        let IpAddr::V4(v4) = ip else { return None };
        if self.ip == Some(v4) && !self.name.is_empty() {
            return Some(&self.name);
        }
        self.peers.iter().find(|p| p.ip == Some(v4) && !p.name.is_empty()).map(|p| p.name.as_str())
    }
}

/// `netbird status --json` 을 실행하지 못한 이유
#[derive(Debug, Clone, PartialEq)]
pub enum StatusError {
    /// CLI 가 없음 (NetBird 미설치)
    Missing,
    /// CLI 는 있지만 상태를 얻지 못함 (데몬이 꺼져 있음 등). 오류 출력의 첫 줄
    Unavailable(String),
}

impl std::fmt::Display for StatusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StatusError::Missing => write!(f, "NetBird 가 설치되어 있지 않습니다"),
            StatusError::Unavailable(e) if e.is_empty() => write!(f, "NetBird 상태를 알 수 없습니다 (NetBird 가 켜져 있는지 확인)"),
            StatusError::Unavailable(e) => write!(f, "NetBird 상태를 알 수 없습니다: {e}"),
        }
    }
}

/// `netbird status --json` 을 실행해서 해석한다
pub fn status() -> Result<Status, StatusError> {
    let mut cmd = command().ok_or(StatusError::Missing)?;
    let out = cmd.args(["status", "--json"]).output().map_err(|e| StatusError::Unavailable(e.to_string()))?;
    let first_err = || String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("").trim().to_string();
    if !out.status.success() {
        return Err(StatusError::Unavailable(first_err()));
    }
    Status::parse(&out.stdout).ok_or_else(|| StatusError::Unavailable(first_err()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 실제 `netbird status --json`(0.85.1, macOS) 출력에서 기기·주소·키만 가짜로 바꾼 것.
    /// 지연 연결은 0.85.1 의 기본값대로 켜져 있다 (lazyConnectionEnabled = true)
    pub const STATUS_JSON: &str = include_str!("testdata/netbird-status.json");

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    /// 고정 데이터의 일부를 바꾼 출력 (실제 출력은 공백 없는 한 줄이라 문자열 치환 대신 JSON 으로 고친다)
    fn edited(f: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) -> Vec<u8> {
        let mut v: serde_json::Value = serde_json::from_str(STATUS_JSON).unwrap();
        f(v.as_object_mut().unwrap());
        serde_json::to_vec(&v).unwrap()
    }

    #[test]
    fn parses_self_and_peers() {
        let s = Status::parse(STATUS_JSON.as_bytes()).unwrap();
        assert_eq!(s.daemon, "Connected");
        assert_eq!(s.ip, Some("100.92.10.1".parse().unwrap()), "netbirdIp 의 /16 은 뗀다");
        assert_eq!(s.name, "mac-pro");
        assert_eq!(s.listen_ip(), Some(ip("100.92.10.1")));
        assert!(s.lazy_connection);
        assert_eq!(s.peers.len(), 3);
        let air = &s.peers[0];
        assert_eq!((air.name.as_str(), air.ip), ("mac-air", Some("100.92.10.2".parse().unwrap())));
        assert!(air.connected);
        assert_eq!(air.connection_type, "P2P");
        let phone = s.peers.iter().find(|p| p.name == "iphone").unwrap();
        assert!(!phone.connected);
        let lab = s.peers.iter().find(|p| p.name == "lab-server").unwrap();
        assert_eq!(lab.connection_type, "Relayed");
        assert!(!lab.relay_address.is_empty());
    }

    #[test]
    fn names_by_address() {
        let s = Status::parse(STATUS_JSON.as_bytes()).unwrap();
        assert_eq!(s.name_of(ip("100.92.10.2")), Some("mac-air"));
        assert_eq!(s.name_of(ip("100.92.10.1")), Some("mac-pro"), "이 Mac 자신");
        assert_eq!(s.name_of(ip("100.92.10.99")), None);
        assert_eq!(s.name_of(ip("::1")), None);
    }

    #[test]
    fn not_listening_unless_connected() {
        for d in ["Idle", "Connecting", "NeedsLogin", "LoginFailed", "SessionExpired"] {
            let s = Status::parse(&edited(|o| {
                o.insert("daemonStatus".into(), d.into());
            }))
            .unwrap();
            assert_eq!(s.daemon, d);
            assert_eq!(s.listen_ip(), None, "{d}");
        }
        // 다른 사용자의 연결이라 자세한 상태가 없는 출력
        let s = Status::parse(br#"{"cliVersion":"0.85.1","daemonVersion":"0.85.1","daemonStatus":"Connected"}"#).unwrap();
        assert_eq!(s.listen_ip(), None);
        assert!(s.peers.is_empty());
    }

    #[test]
    fn old_cli_without_daemon_status() {
        let s = Status::parse(&edited(|o| {
            o.remove("daemonStatus");
        }))
        .unwrap();
        assert_eq!(s.daemon, "");
        assert_eq!(s.listen_ip(), Some(ip("100.92.10.1")));
        let none = edited(|o| {
            o.remove("daemonStatus");
            o.insert("netbirdIp".into(), "".into());
        });
        assert_eq!(Status::parse(&none).unwrap().listen_ip(), None);
    }

    #[test]
    fn rejects_non_json() {
        assert_eq!(Status::parse(b"Daemon status: NeedsLogin\n"), None);
        assert_eq!(Status::parse(b""), None);
        assert_eq!(Status::parse(b"[]"), None);
    }

    #[test]
    fn short_names() {
        assert_eq!(short_name("Mac-Air.netbird.cloud"), "mac-air");
        assert_eq!(short_name(""), "");
    }
}
