# Miles Desktop (Mac 전용 포크)

Mac 한 대를 항상 켜 두고, 다른 Mac에서 그 화면을 원격으로 쓰기 위한 개인용 원격 데스크톱입니다.
[cyanus35/Miles_Desktop](https://github.com/cyanus35/Miles_Desktop) 0.5.2를 포크해서 Windows 부분을 걷어내고, 상시 켜 둔 Mac에 맞게 고쳤습니다.

- **호스트**: 항상 켜 두는 Mac (예: MacBook Pro M4 Pro). 화면을 보내고 입력을 받습니다.
- **클라이언트**: 들고 다니는 Mac (예: MacBook Air M4). 원격 화면 창을 띄웁니다.
- 주고받는 것: 화면(H.264, VideoToolbox 하드웨어 인코딩/디코딩), 키보드, 마우스, 텍스트 클립보드.
- 연결은 접속 키로 암호화됩니다 (Noise NNpsk0 + ChaCha20-Poly1305, 키는 Argon2id로 늘림).

## 원본과 달라진 점

| | 원본 0.5.2 | 이 포크 |
|---|---|---|
| 지원 OS | Windows, macOS | macOS만 |
| 접속 받는 주소 | `0.0.0.0` (같은 공유기의 모든 기기) | **NetBird 주소만** (`listen = netbird:47800`) |
| 잠자기 방지 | 누가 접속해 있는 동안만 | **공유가 켜져 있는 동안 항상** (`keep_awake = always`, 화면은 꺼질 수 있음) |
| 상태 파일 기록 | 매초 | 바뀌면 바로, 그대로면 10초마다 |

## 왜 NetBird인가

두 Mac은 [NetBird](https://netbird.io)(WireGuard 기반 사설망)로 연결합니다. 처음에는 Tailscale을 썼지만,
호스트를 둔 네트워크가 Tailscale 관리 서버(`controlplane.tailscale.com`)의 HTTPS를 막습니다.
그래서 로그인이 시간 초과로 실패했고, 다른 망에서 로그인해 와도 그 네트워크에서는 상대 기기의 위치를 받지 못해 `offline`으로 보였습니다.
같은 와이파이에서 NetBird 클라우드(`api`·`signal`·`app.netbird.io`)는 정상으로 응답해서 NetBird로 옮겼습니다. Tailscale은 더 이상 지원하지 않습니다.

## 설치 (두 Mac 모두)

1. NetBird를 설치하고 두 Mac에서 같은 계정으로 로그인합니다 (아래 [NetBird 설치와 로그인](#netbird-설치와-로그인)).
2. 이 저장소에서 빌드합니다. Rust가 없으면 스크립트가 사용자 폴더에 설치합니다.
   ```bash
   bash build-mac.sh
   ```
   `~/Applications/Miles Desktop.app`이 만들어지고 실행됩니다.

### NetBird 설치와 로그인

1. <https://app.netbird.io/install>에서 macOS용 설치 파일(`.pkg`)을 받아 엽니다. **계속** → **설치**를 누르고 Mac 암호(또는 Touch ID)를 넣습니다.
   Homebrew를 쓴다면 `brew install --cask netbirdio/tap/netbird-ui`도 됩니다.
2. 설치가 끝나면 메뉴 막대에 NetBird 아이콘이 생깁니다. 아이콘 → **Connect**를 누르면 브라우저에 로그인 창이 열립니다.
   두 Mac 모두 **같은 계정**(Google, GitHub, Microsoft 또는 이메일)으로 로그인합니다.
   macOS가 백그라운드 항목이나 네트워크 관련 허용을 물으면 **허용**을 누릅니다.
3. 확인: 터미널에서 다음 명령을 실행합니다.
   ```bash
   netbird status -d
   ```
   `Management: Connected`, `Signal: Connected`가 보이고, 상대 Mac이 `Status: Connected`로 나오면 됩니다.
   각 기기의 이름은 `FQDN: mac-air.netbird.cloud`처럼 보입니다. 앞부분(`mac-air`)이 `allow`에 쓰는 이름입니다.
   이름은 [NetBird 관리 페이지](https://app.netbird.io) → **Peers**에서 기기 이름을 눌러 바꿀 수 있습니다.

### 서명 고정하기 (다시 빌드해도 권한 유지)

macOS는 화면 녹화와 손쉬운 사용 권한을 앱의 **서명**에 묶어 둡니다. 기본 빌드는 로컬 서명(ad-hoc)이라 빌드할 때마다 서명이 달라집니다. 그래서 다시 빌드하면 macOS가 다른 앱으로 보고 권한을 다시 물어야 합니다.

코드 서명 인증서로 서명하면 다시 빌드해도 같은 앱으로 인식되어 권한이 유지됩니다. 호스트 Mac은 업데이트할 때마다 권한을 다시 주러 가기 번거로우니 이렇게 해 두는 것이 좋습니다.

1. 인증서 만들기 (무료 Apple 계정으로 충분): Xcode → Settings → Accounts → 계정 선택 → **Manage Certificates** → **+** → **Apple Development**.
2. 인증서 이름 확인:
   ```bash
   security find-identity -v -p codesigning
   ```
3. 그 이름으로 빌드:
   ```bash
   SIGN_IDENTITY="Apple Development: 이름 (TEAMID)" bash build-mac.sh
   ```

`SIGN_IDENTITY`가 없으면 지금처럼 로컬 서명을 합니다. 이름이 키체인에 없으면 빌드 전에 멈추고 쓸 수 있는 인증서 목록을 보여 줍니다.
로컬 서명에서 인증서 서명으로 처음 바꿀 때는 서명이 바뀌는 것이므로 권한을 한 번 더 줘야 합니다. 그다음부터는 유지됩니다.
이 서명은 이 Mac에서 쓰기 위한 것입니다. 다른 사람에게 배포할 때 필요한 Developer ID 서명이나 공증(notarization)과는 다릅니다.

인증서를 만들거나 쓸 때 자주 막히는 곳:

- **`+`를 눌렀는데 "You already have a current Development certificate"**: 무료 계정은 Apple Development 인증서를 동시에 두 개까지만 가집니다. Manage Certificates에 회색으로 "Not in Keychain"이라고 보이는 인증서는 다른 Mac에서 만든 것이라 개인 키가 그 Mac에만 있습니다. 그 Mac의 **키체인 접근** → 로그인 → 내 인증서에서 인증서를 `.p12`로 내보내 이 Mac으로 옮기거나, 쓰지 않는 인증서를 철회(Revoke)하고 새로 만드세요.
- **키체인 접근 앱이 안 보임**: 최신 macOS에서는 Spotlight가 **암호** 앱을 엽니다. 키체인 접근은 `open "/System/Library/CoreServices/Applications/Keychain Access.app"`으로 엽니다.
- **`.p12`를 열었더니 OSStatus -26276**: 왼쪽에서 iCloud 키체인이 선택된 상태였습니다. **로그인**을 고른 뒤 파일 → 항목 가져오기로 다시 가져오세요.
- **"인증서를 신뢰하지 않음", `0 valid identities found`**: 중간 인증서 Apple WWDR **G3**가 없는 경우입니다(예전 WWDR은 2023년에 만료). [Apple PKI](https://www.apple.com/certificateauthority/)에서 *Worldwide Developer Relations - G3*를 받아 더블클릭해 로그인 키체인에 넣으세요. 신뢰 설정을 "항상 신뢰"로 바꿀 필요는 없습니다.
- `SIGN_IDENTITY`에는 인증서 이름 대신 `security find-identity`가 보여 주는 40자리 SHA-1 값을 넣어도 됩니다.

## 호스트 Mac 설정 (항상 켜 두는 쪽)

1. 대시보드에서 **이 기기 공유**를 켭니다.
2. **시스템 설정 → 개인정보 보호 및 보안**에서 **화면 및 시스템 오디오 녹음**과 **손쉬운 사용**에 Miles Desktop을 허용합니다.
3. 권한을 준 뒤 호스트를 한 번 재시작합니다.
   ```bash
   launchctl kickstart -k gui/$(id -u)/local.milesdesktop.host
   ```
4. 대시보드의 접속 키를 복사해 둡니다 (클라이언트에서 처음 연결할 때 입력).

### 상시 켜 두기 위해 Mac에서 해 둘 것

프로그램이 할 수 없는 부분이라 직접 설정해야 합니다.

- **화면 잠금**: macOS 잠금 화면의 암호 칸은 원격으로 보낸 키 입력을 받지 않을 수 있습니다.
  **시스템 설정 → 잠금 화면**에서 "화면 보호기가 시작되거나 디스플레이가 꺼진 후 암호 요구"를 길게 하거나 끄세요.
- **덮개**: 덮개를 닫고 외부 모니터도 없으면 캡처할 화면이 없습니다. 덮개를 열어 두고 밝기를 낮추거나, 외부 모니터나 HDMI 더미 플러그를 쓰세요.
- **재부팅**: 공유 프로그램은 로그인한 뒤에 시작됩니다. FileVault를 켜 두었다면 재부팅 후 직접 로그인해야 합니다.
  계획된 재시작은 `sudo fdesetup authrestart`로 하고, macOS 자동 업데이트의 자동 재시작은 꺼 두는 걸 권합니다.
- **배터리**: 항상 충전기에 꽂아 두므로 **최적화된 배터리 충전**을 켜 두세요.
- **예비 수단**: macOS 기본 **화면 공유**(고성능 모드)도 NetBird 주소로 켜 두면, 잠금 화면처럼 이 프로그램이 다룰 수 없는 상황에서 쓸 수 있습니다.

## 연결하기 (클라이언트 Mac)

대시보드의 **다른 기기에 연결** 탭에서 호스트 Mac 옆의 **연결**을 누르고, 처음 한 번 접속 키를 입력합니다.
연결이 잠깐 끊겨도 원격 화면 창이 알아서 다시 연결합니다.
MacBook Air 설치부터 기기별 키로 첫 연결까지는 [docs/MACBOOK-AIR.md](docs/MACBOOK-AIR.md)에 단계별로 정리해 두었습니다.

단축키 (control + option + ⌘와 함께): **F** 전체 화면 · **M** 다음 모니터 · **Q** 원격 화면 창 닫기

텍스트 클립보드는 양쪽으로 오갑니다. 연결된 뒤에 복사한 내용만 보내고, 연결 전에 복사해 둔 내용은 보내지 않습니다. 또 1Password, Bitwarden, 암호 앱 같은 비밀번호 관리자가 숨김 항목(`org.nspasteboard.ConcealedType`)으로 복사한 내용은 어느 쪽에서 복사했든 상대 Mac 으로 보내지 않습니다.

한/영 전환: 내 Mac에서 평소처럼(Caps Lock 등) 입력 소스를 바꾸면 원격 Mac도 같은 쪽(한국어/ABC)으로 바뀝니다. 클라이언트는 키를 누를 때와 0.3초마다 입력 소스를 확인합니다. 원격만 바꾸려면 오른쪽 ⌘를 누릅니다(원격에 Control+Space를 보냄). 따라가게 하지 않으려면 클라이언트 설정에서 `sync_input_source = false`로 둡니다.

⌘+C, ⌘+클릭, ⌘Q 같은 키는 원격 Mac으로 갑니다.

**시스템 단축키는 원격 화면이 전체 화면일 때만 원격 Mac으로 갑니다.** 원격 화면 창이 전체 화면이고 맨 앞에 있으면 ⌘Tab, ⌘Space, Ctrl+←/→, Ctrl+↑, ⌘⇧3/4, 미션 컨트롤(F3)·Spotlight(F4) 키를 내 Mac이 가져가지 않고 원격 Mac으로 보냅니다. 창 모드이거나 다른 앱·다른 Space로 가면 내 Mac이 처리합니다.

- **트랙패드 3·4손가락 제스처는 늘 내 Mac이 처리하고 원격으로는 보내지 않습니다.** 전체 화면의 원격 화면에서는 3·4손가락으로 옆 Space로 넘어가거나 미션 컨트롤을 열어 빠져나오면 됩니다. 마우스를 화면 위쪽 끝에 두면 메뉴 막대와 창 버튼이 나오고, control + option + ⌘ + F로도 전체 화면을 끌 수 있습니다.
- 내 Mac(클라이언트)에 **손쉬운 사용** 권한이 있어야 합니다. 처음 전체 화면에 들어갈 때 macOS가 한 번 묻습니다. 권한이 없으면 창 제목에 안내가 보이고 단축키는 지금처럼 내 Mac이 처리합니다. 시스템 설정 → 개인정보 보호 및 보안 → 손쉬운 사용에서 Miles Desktop을 켜면 바로 적용됩니다.
- 미션 컨트롤 키는 원격 Mac의 미션 컨트롤을 열고, Spotlight 키는 원격 Mac에 설정된 Spotlight 단축키(기본 ⌘Space)를 누릅니다.
- 확대/축소·VoiceOver 같은 손쉬운 사용 단축키는 전체 화면에서도 내 Mac이 처리합니다.
- 끄려면 클라이언트 설정에서 `system_shortcuts = off`로 둡니다.
- 전체 화면에서 Ctrl+Space나 🌐 키로 입력 소스를 바꾸면 Caps Lock과 같이 내 Mac이 바뀌고 원격 Mac이 따라옵니다 (`sync_input_source = false`면 원격만 바뀜).

## 누가 제어하고 있는지 알기

원격 세션이 시작되면 호스트 Mac에 알림이 뜨고(접속한 기기 이름, 주소, 사용한 키), 세션 동안 메뉴 막대에 `● 원격 제어 중 · 기기 이름`이 보입니다. 끝나면 다시 알림이 뜹니다.
처음 알림을 띄울 때 macOS가 "스크립트 편집기" 알림을 허용할지 물을 수 있습니다. 알림은 시스템의 `osascript`로 띄우기 때문입니다.
메뉴 막대 표시는 호스트가 비정상 종료해도 5초 안에 스스로 사라집니다. 끄려면 `notify_sessions = false`.

## 기기별 키 (하나만 철회하기)

기본 접속 키(`key`) 외에, 기기마다 이름 붙은 키를 따로 줄 수 있습니다. 한 기기를 잃어버리면 그 키만 철회하면 됩니다.

1. 호스트 대시보드 **접속 정보 → 기기별 키**에 이름(예: `mac-air`)을 넣고 **추가**를 누르면 키가 만들어지고 클립보드로 복사됩니다.
2. 그 기기에서 연결할 때 이 키를 입력합니다.
3. 철회는 **철회**를 두 번 누르면 됩니다. 호스트가 1초 안에 반영해서, 그 키로 제어 중이던 연결과 기다리던 연결을 끊고 이후 접속도 거부합니다.

키는 `~/Library/Application Support/Miles_Desktop/host-keys.conf`(권한 0600)에 `이름 = "키"` 줄로 저장됩니다. 직접 줄을 지워도 똑같이 철회됩니다.
기본 키는 계속 쓰이므로, 모든 기기를 기기별 키로 옮겼다면 `Miles_Desktop_Host --new-key`로 기본 키를 바꿔 아무도 모르게 해 두세요.

통신 규약은 바뀌지 않았습니다. 호스트가 첫 핸드셰이크 메시지를 등록된 키마다 확인해서 맞는 키를 찾으므로, 예전 클라이언트로도 그대로 연결됩니다.

## 설정 파일

**호스트: `~/Library/Application Support/Miles_Desktop/Miles_Desktop_Host.conf`** (처음 실행할 때 만들어짐)

| 항목 | 기본값 | 설명 |
|---|---|---|
| `listen` | `netbird:47800` | `netbird:포트` = NetBird 주소에서만 (NetBird가 연결될 때까지 기다리고, 주소가 바뀌면 다시 엶). `0.0.0.0:47800` = 모든 네트워크 |
| `allow` | (비어 있음) | 접속을 허용할 기기. NetBird 기기 이름(FQDN 앞부분)이나 100.x 주소를 쉼표로 (예: `mac-air, 100.92.10.2`). 비우면 키만 맞으면 허용 |
| `notify_sessions` | `true` | 원격 세션이 시작·끝날 때 알림, 세션 동안 메뉴 막대에 `● 원격 제어 중 · 기기 이름` 표시 |
| `keep_awake` | `always` | `always` = 공유가 켜져 있는 동안 잠자기 방지. `session` = 접속 중에만 |
| `key` | 자동 생성 | 접속 키. `Miles_Desktop_Host --new-key`로 새로 만들기. 직접 정하면 16자 이상 |
| `max_fps` | `60` | 초당 최대 프레임 |
| `bitrate_kbps` | `20000` | 화질. 회선이 느리면 `8000` 정도로 |
| `downscale` | `auto` | `auto`는 가로 3200px 넘는 화면만 절반으로 줄임 |
| `clipboard` | `true` | 클립보드 동기화 |
| `ctrl_as_command` | `false` | 상대의 Ctrl을 ⌘로 바꿔 받기 (Mac끼리는 `false`) |

예전 설정 파일에 `listen = 0.0.0.0:포트`나 `listen = tailscale:포트`가 있으면, 호스트가 시작할 때 한 번만 `listen = netbird:포트`로 바꿉니다. 원본은 `Miles_Desktop_Host.conf.bak`(이미 있으면 `.bak.1`, `.bak.2` …, 권한 0600)으로 남기고, 대시보드 활동 기록에도 남깁니다. 그 뒤에 일부러 다시 `0.0.0.0`으로 바꾸면 경고만 하고 그대로 둡니다. 다시 `tailscale:`로 바꾸면 지원하지 않는다고 알리고 접속을 받지 않습니다. `listen`이나 `keep_awake` 줄이 없으면 각각 `netbird:47800`, `always`로 동작합니다.
바꾼 설정은 호스트를 재시작하면 적용됩니다 (위의 `launchctl kickstart` 명령).

**클라이언트: `~/.config/miles_desktop/client.conf`** (없어도 됨): `scroll_speed`, `clipboard`, `fullscreen`, `system_shortcuts`(`fullscreen` 기본 / `off`) 등.

## NetBird 접근 정책으로 포트를 내 기기에만 열기

`allow`는 호스트가 연결을 받은 뒤 주소로 거르는 것이고, NetBird 접근 정책은 그 전에 네트워크에서 막습니다. 둘 다 해 두면 안전합니다.
NetBird는 처음에 모든 기기끼리 모든 포트를 여는 **Default** 정책을 만들어 둡니다. [관리 페이지](https://app.netbird.io)에서 다음과 같이 좁힙니다.

1. **Peers**에서 Pro를 눌러 그룹 `miles-host`에, Air를 눌러 그룹 `miles-client`에 넣습니다 (**Assigned Groups**에 새 이름을 입력하면 그룹이 만들어집니다).
2. **Access Control → Policies → Add Policy**: Source `miles-client`, Destination `miles-host`, Protocol **TCP**, Ports `47800`, 이름은 `miles-desktop`으로 저장합니다.
3. SSH, 파일 공유처럼 원래 쓰던 접근이 있으면 그 정책도 만든 뒤, **Default** 정책을 끕니다.
4. Air에서 연결이 되는지, 다른 기기(예: 휴대폰)에서는 47800이 막히는지 확인합니다.

랩실처럼 다른 사람과 같은 NetBird 계정(조직)을 쓴다면 Default 정책을 끄기 전에 관리자와 상의하세요.

## 잘 안 될 때

- **시간 초과**: 두 Mac 모두 NetBird가 연결되어 있는지(`netbird status`) 확인하세요. 호스트 활동 기록에 "NetBird 가 꺼져 있습니다", "NetBird 로그인이 필요합니다" 같은 문장이 있으면 호스트 쪽 NetBird 문제입니다. 접근 정책을 바꿨다면 47800이 Air에 열려 있는지도 보세요.
- **바로 끊김 (키를 묻지도 않음)**: `allow`에 이 기기가 없습니다. 호스트 활동 기록에 "허용 목록에 없는 기기"가 남습니다.
- **인증 실패**: 접속 키를 확인하세요. 한 기기에서 다섯 번 연달아 틀리면 1분 동안, 모든 기기를 합쳐 1분에 20번 넘게 틀리면 5분 동안 새 접속을 모두 막습니다.
- **대시보드에 "접속 키가 너무 짧습니다"**: 직접 정한 키는 16자 이상이어야 합니다. `Miles_Desktop_Host --new-key`로 새로 만들거나 키를 늘린 뒤 호스트를 다시 시작하세요. 자동 생성 키(`XXXXX-XXXXX-XXXXX-XXXXX`)는 그대로 쓸 수 있습니다.
- **화면이 까맣거나 멈춤**: 호스트가 잠겼거나 덮개가 닫혔을 가능성이 큽니다.
- **다시 빌드한 뒤 입력이 안 됨**: 로컬 서명이라 macOS가 새 프로그램으로 봅니다. 시스템 설정의 두 권한에서 예전 항목을 지우고 다시 허용하세요. 매번 이러지 않으려면 [서명 고정하기](#서명-고정하기-다시-빌드해도-권한-유지)를 보세요.

호스트 로그는 대시보드의 **로그** 버튼, 또는 `~/Library/Application Support/Miles_Desktop/Miles_Desktop_Host.log`에 있습니다.

## 개발

```bash
cargo build --release -p miles-panel -p miles-host -p miles-client
cargo test --workspace
```

- `common`: 통신 규약, 암호화, 설정 파일
- `host`: 화면을 보내고 입력을 받는 공유 프로그램 (ScreenCaptureKit, VideoToolbox, CGEvent)
- `client`: 원격 화면 창 (VideoToolbox 디코딩, winit)
- `panel`: 대시보드 (WKWebView)

## 라이선스

MIT. 원본 저작권 표시는 [LICENSE](LICENSE)에 그대로 있습니다.
