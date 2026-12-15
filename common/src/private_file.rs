//! 비밀값(접속 키)이 든 파일: 나만 읽고 쓸 수 있게(0600) 쓴다.

use std::path::{Path, PathBuf};

/// 나만 읽고 쓸 수 있게 (rw-------)
pub const PRIVATE_MODE: u32 = 0o600;

/// 접속 키가 든 파일 쓰기: 처음부터 0600 으로 만든 임시 파일에 쓰고 바꿔 넣는다
/// (잠깐이라도 다른 사용자가 읽을 수 있는 순간이 없고, 쓰다 끊겨도 반쯤 쓴 파일이 남지 않는다).
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(PRIVATE_MODE).open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    // umask 와 상관없이 정확히 0600
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(PRIVATE_MODE))?;
    std::fs::rename(&tmp, path)
}

/// 파일 권한이 0600 보다 넓으면 0600 으로 고친다. 고쳤으면 예전 권한(8진수)을 돌려준다
pub fn ensure_private(path: &Path) -> std::io::Result<Option<u32>> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode() & 0o777;
    if mode & !PRIVATE_MODE == 0 {
        return Ok(None);
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(PRIVATE_MODE))?;
    Ok(Some(mode))
}
