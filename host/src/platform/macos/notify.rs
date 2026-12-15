//! 원격 세션 알아차림: macOS 알림과 메뉴 막대의 '원격 제어 중' 표시.
//!
//! 호스트는 GUI 이벤트 루프가 없는 백그라운드 프로세스라 둘 다 시스템의 osascript 로 띄운다.
//! 글은 스크립트에 끼워 넣지 않고 인자로 넘긴다 (기기 이름에 따옴표가 있어도 스크립트가 깨지지 않도록).

use std::path::Path;
use std::process::{Child, Command, Stdio};

const OSASCRIPT: &str = "/usr/bin/osascript";
const INDICATOR_JS: &str = include_str!("indicator.js");

/// 알림 스크립트 (인자: 제목, 본문)
pub fn notification_command(title: &str, body: &str) -> Command {
    let mut c = Command::new(OSASCRIPT);
    c.args([
        "-e",
        "on run argv",
        "-e",
        "display notification (item 2 of argv) with title (item 1 of argv)",
        "-e",
        "end run",
        title,
        body,
    ]);
    c
}

/// macOS 알림을 띄운다 (기다리지 않음)
pub fn notify(title: &str, body: &str) {
    let mut c = notification_command(title, body);
    if let Ok(mut child) = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// 세션 동안 메뉴 막대에 떠 있는 '원격 제어 중' 표시. 없어질 때 표시도 닫는다.
pub struct SessionIndicator(Option<Child>);

impl SessionIndicator {
    pub fn indicator_command(label: &str, tooltip: &str, live_file: &Path) -> Command {
        let mut c = Command::new(OSASCRIPT);
        c.args(["-l", "JavaScript", "-e", INDICATOR_JS]).arg(label).arg(tooltip).arg(live_file);
        c
    }

    pub fn start(label: &str, tooltip: &str, live_file: &Path) -> SessionIndicator {
        let child = Self::indicator_command(label, tooltip, live_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();
        SessionIndicator(child)
    }

    #[cfg(test)]
    fn running(&mut self) -> bool {
        self.0.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }
}

impl Drop for SessionIndicator {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_compile() {
        let dir = std::env::temp_dir().join(format!("miles-notify-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        // 알림: 실제로 띄우지 않고 컴파일만
        let st = Command::new("/usr/bin/osacompile")
            .args(["-o"])
            .arg(dir.join("n.scpt"))
            .args(["-e", "on run argv", "-e", "display notification (item 2 of argv) with title (item 1 of argv)", "-e", "end run"])
            .status()
            .unwrap();
        assert!(st.success());
        let js = dir.join("i.js");
        std::fs::write(&js, INDICATOR_JS).unwrap();
        let st = Command::new("/usr/bin/osacompile").args(["-l", "JavaScript", "-o"]).arg(dir.join("i.scpt")).arg(&js).status().unwrap();
        assert!(st.success());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_goes_in_as_arguments() {
        let c = notification_command("제목 \"따옴표\"", "본문'); do shell script \"x");
        let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args.last().unwrap(), "본문'); do shell script \"x", "본문은 스크립트가 아니라 인자로");
        assert!(args.iter().filter(|a| a.contains("do shell script")).count() == 1);
    }

    /// 표시가 실제로 뜨고, host-live 가 낡으면 스스로 끝나는지 (메뉴 막대에 몇 초 동안 보인다)
    #[test]
    #[ignore = "화면에 메뉴 막대 항목이 몇 초 보인다: cargo test -- --ignored"]
    fn indicator_exits_when_live_file_goes_stale() {
        let dir = std::env::temp_dir().join(format!("miles-ind-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let live = dir.join("host-live");
        std::fs::write(&live, "1").unwrap();
        let mut ind = SessionIndicator::start("● 시험", "시험", &live);
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            std::fs::write(&live, "1").unwrap();
        }
        assert!(ind.running());
        // 마지막 갱신 뒤 5초 안에 끝나야 한다 (README: 호스트가 비정상 종료해도 5초 안에 사라짐)
        std::thread::sleep(std::time::Duration::from_millis(4500));
        assert!(!ind.running(), "host-live 가 낡으면 5초 안에 끝나야 함");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
