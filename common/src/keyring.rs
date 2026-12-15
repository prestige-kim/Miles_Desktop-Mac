//! 기기별 접속 키 (호스트 상태 폴더의 `host-keys.conf`, 권한 0600).
//!
//! ```text
//! # 기기별 접속 키. 대시보드에서 추가·철회합니다.
//! mac-air = "ABCDE-FGHJK-LMNPQ-RSTUV"
//! ```
//!
//! 호스트 설정의 `key` (기본 키)와 함께 모두 받아들인다. 한 줄을 지우면 그 키만 철회된다.
//! 통신 규약은 그대로다: 호스트가 첫 핸드셰이크 메시지를 각 키로 확인해 맞는 키를 찾는다.

use std::path::Path;

use crate::private_file::write_private;
use crate::secure::generate_key;

pub const FILE_NAME: &str = "host-keys.conf";
pub const MAX_NAME_CHARS: usize = 32;

const HEADER: &str = "# Miles Desktop 기기별 접속 키 (이름 = \"키\").\n\
                      # 대시보드의 '기기별 키'에서 추가·철회합니다. 줄을 지우면 그 키로는 더 접속할 수 없습니다.\n";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceKey {
    pub name: String,
    pub key: String,
}

/// 키 이름: 1~32자, 글자·숫자·공백·`-`·`_`·`.` (설정 줄을 깨뜨리는 `=` `"` `#` 은 안 됨)
pub fn valid_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty()
        && n.chars().count() <= MAX_NAME_CHARS
        && n.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
}

/// 파일 내용 → 키 목록. 이름이 이상하거나 겹치는 줄은 건너뛴다 (겹치면 앞의 것)
pub fn parse(text: &str) -> Vec<DeviceKey> {
    let mut out: Vec<DeviceKey> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let Some((name, value)) = t.split_once('=') else { continue };
        let name = name.trim();
        let mut value = value.trim();
        if let Some(v) = value.strip_prefix('"') {
            value = v.split('"').next().unwrap_or(v);
        }
        let value = value.trim();
        if !valid_name(name) || value.is_empty() || out.iter().any(|k| k.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        out.push(DeviceKey { name: name.to_string(), key: value.to_string() });
    }
    out
}

pub fn serialize(keys: &[DeviceKey]) -> String {
    let mut s = String::from(HEADER);
    for k in keys {
        s.push_str(&format!("{} = \"{}\"\n", k.name.trim(), k.key));
    }
    s
}

pub fn load(path: &Path) -> Vec<DeviceKey> {
    std::fs::read_to_string(path).map(|t| parse(&t)).unwrap_or_default()
}

/// 새 키를 만들어 저장한다 (자동 생성 형식). 같은 이름이 있으면 오류
pub fn add(path: &Path, name: &str) -> Result<DeviceKey, String> {
    let name = name.trim();
    if !valid_name(name) {
        return Err(format!("키 이름은 1~{MAX_NAME_CHARS}자의 글자·숫자·공백·-_. 만 쓸 수 있습니다"));
    }
    let mut keys = load(path);
    if keys.iter().any(|k| k.name.eq_ignore_ascii_case(name)) {
        return Err(format!("'{name}' 이름의 키가 이미 있습니다"));
    }
    let k = DeviceKey { name: name.to_string(), key: generate_key() };
    keys.push(k.clone());
    write_private(path, serialize(&keys).as_bytes()).map_err(|e| format!("키를 저장하지 못했습니다: {e}"))?;
    Ok(k)
}

/// 이름의 키를 지운다 (철회). 지웠으면 true
pub fn revoke(path: &Path, name: &str) -> Result<bool, String> {
    let mut keys = load(path);
    let before = keys.len();
    keys.retain(|k| !k.name.eq_ignore_ascii_case(name.trim()));
    if keys.len() == before {
        return Ok(false);
    }
    write_private(path, serialize(&keys).as_bytes()).map_err(|e| format!("키 파일을 저장하지 못했습니다: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(valid_name("mac-air"));
        assert!(valid_name("맥북 에어 2.0"));
        assert!(!valid_name(""));
        assert!(!valid_name("   "));
        assert!(!valid_name("a=b"));
        assert!(!valid_name("a\"b"));
        assert!(!valid_name("#x"));
        assert!(!valid_name(&"x".repeat(33)));
    }

    #[test]
    fn parse_skips_bad_and_duplicate_lines() {
        let text = "# c\nmac-air = \"AAAAA-BBBBB-CCCCC-DDDDD\"\nbad\"name = \"x\"\nMAC-AIR = \"dup\"\nphone = plain-value\nempty = \"\"\n";
        let k = parse(text);
        assert_eq!(
            k,
            vec![
                DeviceKey { name: "mac-air".into(), key: "AAAAA-BBBBB-CCCCC-DDDDD".into() },
                DeviceKey { name: "phone".into(), key: "plain-value".into() },
            ]
        );
        assert_eq!(parse(&serialize(&k)), k, "저장했다가 읽으면 같다");
    }

    #[test]
    fn add_and_revoke_keep_file_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("miles-keyring-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(FILE_NAME);

        let air = add(&p, "mac-air").unwrap();
        let phone = add(&p, "phone").unwrap();
        assert_ne!(air.key, phone.key);
        assert!(add(&p, "MAC-AIR").is_err(), "이름은 대소문자 구분 없이 하나");
        assert!(add(&p, "a=b").is_err());
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);

        assert_eq!(revoke(&p, "mac-air"), Ok(true));
        assert_eq!(revoke(&p, "mac-air"), Ok(false));
        assert_eq!(load(&p), vec![phone]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
