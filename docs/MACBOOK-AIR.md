# MacBook Air(클라이언트) 설치와 첫 연결

MacBook Pro(호스트)는 [README](../README.md)대로 설치하고 **이 기기 공유**를 켜 둔 상태라고 가정합니다.
Air는 원격 화면을 띄우기만 하므로 화면 녹화나 손쉬운 사용 권한이 필요 없습니다.

## 1. Tailscale (직접 해야 하는 단계)

1. Air에 [Tailscale](https://tailscale.com/download)을 설치합니다 (Mac App Store 판이나 standalone 판 모두 됩니다).
2. 메뉴 막대의 Tailscale 아이콘 → **Log in** → Pro와 **같은 계정**으로 로그인합니다.
3. 처음 켤 때 macOS가 묻는 **VPN 구성 추가**에서 **허용**을 누릅니다.
4. 확인: Air 터미널에서 다음 명령을 실행해 Pro가 보이는지 봅니다.

   ```bash
   /Applications/Tailscale.app/Contents/MacOS/Tailscale status
   ```

   Pro 줄에 `100.x.y.z  <pro 이름>  …  macOS  -` 처럼 나오면 됩니다 (`offline`이면 Pro의 Tailscale을 켜세요).
   이때 보이는 Air의 기기 이름(예: `mac-air`)을 적어 둡니다. 5단계의 `allow`에 씁니다.

## 2. 앱 받기: 둘 중 하나

### A. Pro에서 만든 zip을 옮기기 (Air에 개발 도구를 깔지 않음, 권장)

Pro에서:

```bash
cd ~/Desktop/MilesDesktop-Mac/MacRemote
```

```bash
SIGN_IDENTITY="Apple Development: 이름 (TEAMID)" bash build-mac.sh --dist arm
```

(인증서가 아직 없으면 `SIGN_IDENTITY=…` 없이 실행해도 됩니다. Air에는 권한이 필요 없어서 ad-hoc 서명으로도 충분합니다.)

`dist/mac/Miles_Desktop-<버전>-macOS-AppleSilicon.zip`을 AirDrop으로 Air에 보냅니다. Air에서:

1. zip을 풀고 `Miles Desktop.app`을 **응용 프로그램** 폴더로 옮깁니다.
2. 처음 열 때 "확인되지 않은 개발자" 경고가 나오면 **완료**를 누르고,
   **시스템 설정 → 개인정보 보호 및 보안** 맨 아래의 **그래도 열기**를 누른 뒤 암호(또는 Touch ID)를 넣습니다.

### B. Air에서 직접 빌드

저장소를 Air로 복사한 뒤(AirDrop, 외장 디스크 등) 그 폴더에서:

```bash
bash build-mac.sh
```

처음이면 Xcode 명령줄 도구 설치 창이 뜹니다. **설치**를 누르고, 끝나면 같은 명령을 다시 실행합니다.
Rust는 스크립트가 사용자 폴더에 설치합니다. 결과는 `~/Applications/Miles Desktop.app`이고 빌드가 끝나면 바로 열립니다.

## 3. 기기별 키 만들기 (Pro에서)

Air 전용 키를 만들어 두면, Air를 잃어버렸을 때 그 키만 철회할 수 있습니다.

1. Pro의 Miles Desktop 대시보드 → **접속 정보** → **기기별 키**.
2. 이름에 `mac-air`를 넣고 **추가**를 누릅니다. 키(`XXXXX-XXXXX-XXXXX-XXXXX`)가 만들어지고 클립보드에 복사됩니다.
3. 이 키를 Air로 옮깁니다. 직접 보고 입력하는 게 가장 안전합니다.
   유니버설 클립보드로 붙여 넣어도 되지만(같은 Apple 계정 기기끼리 암호화), 메신저나 메일로는 보내지 마세요.

## 4. 첫 연결 (Air에서)

1. Air에서 **Miles Desktop**을 엽니다. **이 기기 공유**는 꺼 둡니다 (Air는 클라이언트로만 씁니다).
2. **다른 기기에 연결** 탭에 Tailscale 기기 목록이 나옵니다. Pro 옆의 **연결**을 누릅니다.
3. 접속 키를 묻는 칸에 3단계의 기기별 키를 넣습니다. 키는 Air의
   `~/Library/Application Support/Miles_Desktop/devices.json`(권한 0600)에 저장되어 다음부터는 묻지 않습니다.
4. 원격 화면 창이 뜨면 성공입니다. Pro에는 "원격 제어 시작" 알림이 뜨고, 메뉴 막대에 `● 원격 제어 중 · mac-air`가 보이며,
   대시보드 활동 기록에 `연결됨: 100.x.y.z — 제어 시작 · 키: mac-air`가 남습니다.

연결이 안 되면 [README의 '잘 안 될 때'](../README.md#잘-안-될-때)를 보세요. 자주 보는 경우:

| Air에서 보이는 것 | Pro 활동 기록 | 원인 |
|---|---|---|
| 시간 초과 | (없음) | 어느 한쪽 Tailscale이 꺼져 있음 |
| 키를 묻지도 않고 끊김 | 허용 목록에 없는 기기의 접속 거부 | `allow`에 Air가 없음 |
| 인증 실패 | 인증 실패: 100.x (접속 키 불일치) | 키를 잘못 입력. 다섯 번 틀리면 1분 동안 막힘 |
| 연결 직후 끊김 | 철회된 키 … 끊었습니다 | 그 기기별 키가 철회됨. Pro에서 새로 추가 |

## 5. 마무리: 접속을 Air로 좁히기 (Pro에서)

Air로 연결되는 걸 확인한 뒤에 합니다.

1. Pro의 `~/Library/Application Support/Miles_Desktop/Miles_Desktop_Host.conf`에서 `allow = mac-air`(1단계에서 적은 이름)로 바꾸고
   호스트를 다시 시작합니다.

   ```bash
   launchctl kickstart -k gui/$(id -u)/local.milesdesktop.host
   ```

2. 모든 기기를 기기별 키로 옮겼다면 기본 키는 아무도 모르게 바꿔 둡니다.

   ```bash
   ~/Applications/"Miles Desktop.app"/Contents/MacOS/Miles_Desktop_Host --new-key
   ```

   그 뒤 호스트를 위 명령으로 다시 시작합니다.

3. 더 좁히려면 [README의 Tailscale ACL](../README.md#tailscale-acl로-포트를-내-기기에만-열기) A안을 씁니다.

## 업데이트

- A로 설치했다면 Pro에서 zip을 다시 만들어 같은 방법으로 덮어씁니다. 저장된 키(`devices.json`)는 그대로 남습니다.
- B로 설치했다면 새 소스를 받아 `bash build-mac.sh`를 다시 실행합니다.
