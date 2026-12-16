# 작업 현황 (mac-only 브랜치)

친구의 [Miles_Desktop](https://github.com/cyanus35/Miles_Desktop)(upstream)을 바탕으로 Mac에서 Mac으로 원격 제어하는 fork입니다.
사용 방식: MacBook Pro M4 Pro(항상 켜 둔 **호스트**) ← MacBook Air M4(**클라이언트**), NetBird로 연결.
처음에는 Tailscale을 썼지만 호스트를 둔 네트워크가 Tailscale 관리 서버를 막아서 2026-12-16에 NetBird로 바꿨습니다 ([README](../README.md#왜-netbird인가)).

2026-12-15 기준입니다. 단위 테스트와 MacBook Pro 한 대에서의 localhost 확인까지 했고, 두 Mac 사이의 실제 연결은 아직 확인하지 않았습니다.

## 작업 규칙

- 커밋은 [CONTRIBUTING.md](../CONTRIBUTING.md)를 따릅니다. 내 git 계정으로 하고, AI 표기(`Co-Authored-By: Claude`, "Generated with …")는 넣지 않습니다.
- 고치는 것마다 별도 커밋으로 하고, 되도록 테스트를 같이 추가합니다.
- `common/src/secure.rs`의 통신 규약(`PROTOCOL_VERSION` 포함)은 바꾸지 않습니다. 바꿔야 하면 설계를 먼저 정리해 확인을 받습니다.
- push나 PR은 따로 정하기 전에는 하지 않습니다. `upstream`은 친구 저장소입니다.
- 빌드: `export PATH="$HOME/.cargo/bin:$PATH"` 뒤에 `cargo build --release` 또는 `bash build-mac.sh`. 빌드 결과물 `target/`은 `.gitignore`에 들어 있습니다.

## 지금까지 한 것 (오래된 순)

| 커밋 | 내용 |
|---|---|
| ae16cb7 | macOS 전용으로 정리 (Windows 코드 제거) |
| 118b7d3 | `keep_awake = always`: 호스트 Mac 잠자기 방지 |
| 63211d4 | `listen = tailscale:47800`: Tailscale 주소에만 열기 |
| 7f35f7c | 상태 파일 heartbeat (대시보드가 호스트 멈춤을 알아챔) |
| f6ea7bd | 문서 정리, 0.6.0 |
| 3d1affb | CONTRIBUTING.md 커밋 규칙 |
| e43c7c8 | 1. 노출 범위: 기본 listen `tailscale:47800`, 기존 `0.0.0.0` 설정을 한 번 이전(.bak 백업), `tailscale ip -4` 우선 |
| 38efb67 | 2. 접속 허용 목록 `allow =` (기기 이름 또는 100.x 주소, 핸드셰이크 전에 확인), README에 Tailscale ACL 예시 |
| 7ca48a8 | 3. 인증 강화: IP별 제한 + 전체 잠금(1분에 실패 20회 초과 → 5분 거부), 직접 정한 키는 16자 이상 |
| 7b7c8a9 | 4. 비밀값 보관: 설정·키 파일 0600 강제와 시작 시 수정, `write_key`는 `key =` 줄만 바꿈 |
| a52967b | 5. 기기별 키: `host-keys.conf`, 대시보드에서 추가·철회, 철회하면 즉시 그 연결을 끊음. 프로토콜은 그대로 (호스트가 첫 메시지를 키마다 확인) |
| e890fea | 6. 알아차림: 세션 시작·끝 알림, 세션 중 메뉴 막대에 `● 원격 제어 중 · 기기 이름` (`notify_sessions`) |
| 6508d61 | 7. 클립보드: `org.nspasteboard.ConcealedType` 항목(비밀번호 관리자)은 보내지 않음 |
| f8dbdf0 | 8. 서명: `SIGN_IDENTITY`로 인증서 서명, 없으면 ad-hoc. README에 권한 유지 설명 |
| 78c03fa | clippy 경고 6개 정리 (upstream 코드, 동작 변화 없음) |
| 39db7fc | 실기기 확인 H4: IP별 차단을 활동 기록에 차단마다 한 번만 남김 |
| 02ebed0 | [docs/MACBOOK-AIR.md](MACBOOK-AIR.md): Air 설치·첫 연결·기기별 키 안내 |
| 5e17a95 | 클라이언트 로그의 "연결 끊김:" 중복 |
| 1b047f0 | NetBird 전환 ①: `common/src/netbird.rs` (CLI 찾기, `netbird status --json` 해석) |
| f261396 | NetBird 전환 ②: `listen = netbird:47800` (NetBird 주소에서만, 연결될 때까지 기다림, 주소가 바뀌면 다시 엶) |
| d65bd00 | NetBird 전환 ③: `allow` 기기 이름과 활동 기록의 기기 이름을 NetBird 피어 목록에서 |
| a6b9302 | NetBird 전환 ④: `listen = tailscale:포트` → `netbird:포트` 한 번 이전 (.bak 0600, 기존 .bak은 덮어쓰지 않음) |
| ed9bf23 | NetBird 전환 ⑤: 대시보드의 다른 기기 목록·상태 표시 |
| e2361e6 | 테스트 고정 데이터를 실제 NetBird 0.85.1 출력(이름·주소·키만 가짜)으로 |
| cd56f70 | 한/영: 클라이언트 Mac 의 입력 소스(한국어/ABC)를 호스트가 따라감 (Caps Lock 이 원격으로 가지 않던 문제) |
| a8d6e2e | ⌘+스크롤이 원격에서 그냥 스크롤로 가던 문제 |

테스트: `cargo test --workspace`는 모두 통과합니다(client 9, common 19, host 43, panel 4). 메뉴 막대 표시 테스트 1개는 화면에 뜨기 때문에 `-- --ignored`로 따로 돌립니다.
`cargo clippy --workspace --all-targets`는 경고 없이 통과합니다.

## 남은 일

1. ~~clippy 경고 6개 정리~~ (78c03fa)
2. **서명 고정**: Xcode에서 Apple Development 인증서를 만들고 `SIGN_IDENTITY`로 빌드합니다. 다시 빌드해도 권한이 유지되는지 확인합니다. 이 경로는 인증서가 없어 아직 돌려 보지 못했습니다.
3. **실기기 확인**: 아래 체크리스트. localhost로 할 수 있는 항목은 끝났고, NetBird·Air가 필요한 항목이 남았습니다.
4. ~~MacBook Air 쪽 안내~~ ([MACBOOK-AIR.md](MACBOOK-AIR.md), 02ebed0)
5. ~~커밋 작성자 이메일~~: 모든 커밋을 GitHub 계정(`prestige-kim`)과 noreply 주소로 바꿈 (2026-12-16)
6. **배포**: 내 GitHub 저장소에 public으로 올림. `mac-only` 브랜치만 올리고 `backup/` 브랜치는 올리지 않습니다.

## 실기기 확인 체크리스트

결과: **통과**, **실패**(고친 커밋), **부분**(일부만 확인), **미확인**. 날짜는 확인한 날입니다.
"localhost"는 MacBook Pro에서 임시 설정 폴더(`--config`, `MILES_STATE_DIR`)로 호스트를 띄우고, 같은 Mac의 클라이언트로 `127.0.0.1`에 접속해 확인한 것입니다.
NetBird를 거친 실제 Air → Pro 연결은 아직 아닙니다.

호스트(MacBook Pro):

| # | 항목 | 결과 | 확인 방법·메모 |
|---|---|---|---|
| H1 | NetBird 로그인 뒤 NetBird 주소(`netbird status --ipv4`)에서만 listen (`lsof -iTCP:47800 -sTCP:LISTEN`) | 통과 | 12-16: NetBird 설치 전에는 "NetBird 가 설치되어 있지 않습니다 (2초마다 다시 시도)"로 기다리다가, 로그인하자 재시작 없이 `100.x.x.x:47800` 한 줄만 LISTEN. `127.0.0.1`·LAN 주소로는 거부. 설정의 `listen = tailscale:47800`은 첫 시작에 `netbird:47800`으로 바뀌고 원본 `.bak`(0600) 생성 |
| H2 | `listen = 0.0.0.0:…` 설정이 경고와 함께 한 번만 이전되고 `.bak`(0600) 생성 | 통과 | localhost, 12-15. 두 번째 시작에는 이전·경고 없음 |
| H3 | `allow =`에 없는 기기가 핸드셰이크 전에 끊기고 활동 기록에 남음 | 통과 | 12-16, Air → Pro (NetBird): `allow = lab-server` 로 재시작하자 Air 의 자동 재접속이 "허용 목록에 없는 기기의 접속 거부: mac-air" 로 거부(여러 번 시도에 기록 1줄). `allow = mac-air` 로 바꾸자 1.6초 만에 다시 연결. 기기 이름은 NetBird 피어 목록(fqdn 첫 부분)에서 찾음. 확인 뒤 `allow =` 비움으로 되돌림. localhost 에서 주소(100.x)로 거르는 것도 12-15 확인 |
| H4 | 잘못된 키 반복 → IP별 제한 → 전체 잠금(5분), 활동 기록에 한 번만 | 실패 → 고침 | localhost, 12-15: 다섯 번 틀린 뒤 IP별 차단은 동작했지만, 차단된 주소가 다시 시도할 때마다 "차단 중인 주소의 접속 거부"가 한 줄씩 쌓였음 → 39db7fc에서 차단마다 한 번만 기록. 다시 확인해 9번 시도에 차단 기록 1줄. 전체 잠금은 주소가 21개 이상 필요해 단위 테스트로만 확인 |
| H5 | 직접 정한 15자 키면 시작 거부, 대시보드에 이유 | 통과 | localhost, 12-15: 접속을 받지 않고 `host-status.json`의 `state = error`, `note`에 이유 |
| H6 | 설정·`host-keys.conf`·`.bak` 모두 0600, 644로 바꾸면 시작할 때 고침 | 통과 | localhost, 12-15: 세 파일 모두 644 → 600으로 고치고 활동 기록에 남김 |
| H7 | `--new-key`가 `key =` 줄만 바꿈 | 통과 | 12-15: `keyframe_interval`, `keyboard_layout` 줄을 넣고 실행 → diff는 `key =` 한 줄 |
| H8 | 기기별 키 추가 → 그 키로 연결 → 철회하면 1초 안에 끊김 | 부분 | localhost, 12-15: `mac-air` 키로 "연결됨 … 키: mac-air", 줄을 지우고 0.26초 뒤 철회 기록, 0.5초 뒤 연결 종료, 다시 접속하면 인증 실패. 대시보드 버튼과 Air에서의 연결은 미확인 |
| H9 | 세션 시작·끝 알림이 실제로 뜸 | 통과 | 12-15, 서명된 앱의 호스트로 localhost 세션: 시작 알림과 끝 알림이 모두 뜨는 것을 사용자가 화면에서 확인 |
| H10 | 세션 중 메뉴 막대 표시, 끝나거나 강제 종료하면 5초 안에 사라짐 | 실패 → 고침 | 서명된 앱의 호스트를 임시 설정(`127.0.0.1:47801`)으로 띄우고 같은 Mac에서 보기 전용 접속, 12-15. 표시는 1초 안에 뜨고 세션이 끝나면 1초 안에 사라짐. 하지만 `kill -9` 뒤에는 5.9초 걸렸음 → f6f2e3e에서 낡음 기준을 5초에서 3초로 줄임. 다시 3번 재 보니 2.4–2.6초 |
| H11 | `SIGN_IDENTITY` 빌드 뒤 다시 빌드해도 화면 녹화·손쉬운 사용 권한 유지 | 통과 | 12-15: Apple Development 인증서로 서명 → 두 권한을 켜고 재시작하니 권한 경고 없음 → 바이너리가 달라지게(`RUSTFLAGS="-C metadata=…"`, CDHash 1287…→3d61…) 다시 빌드·설치 → 재시작한 호스트에 권한 경고 없음. 권한 확인은 호스트의 시작 검사(화면 기록 사전 확인, 손쉬운 사용 신뢰) 기준이고 실제 캡처·입력은 세션에서 다시 봐야 함 |
| H12 | 로그아웃·재부팅 뒤 LaunchAgent로 다시 뜨고, 화면이 잠겨 있어도 연결됨 | 부분 | 12-16 재부팅: LaunchAgent 가 로그인 뒤 호스트를 띄움. 공유가 꺼진 채(`host-disabled`) 시작했는데, 로그상 재부팅 약 30초 전에 이전 호스트가 "꺼짐"을 기록함 → 꺼짐 표시는 대시보드 스위치로만 만들어지므로 Pro 의 대시보드에서 꺼진 것 (버그 아님, 꺼짐은 재부팅해도 유지되는 설계). 다시 켠 뒤 `100.x.x.x:47800` 에서 listen, Air 접속 성공. 공유가 켜진 채 재부팅하는 경우와 화면이 잠긴 상태의 연결은 미확인 |

클라이언트(MacBook Air):

| # | 항목 | 결과 | 확인 방법·메모 |
|---|---|---|---|
| C1 | 비밀번호 관리자에서 복사한 항목은 넘어가지 않고 일반 텍스트는 양쪽으로 | 미확인 | |
| C2 | 기본 키와 기기별 키 모두로 연결 | 부분 | 12-16: Air → Pro 를 기본 키로 연결(NetBird P2P). 기기별 키(`mac-air`)로 Air 에서 연결은 미확인. localhost 에서는 기기별 키 연결 확인 (H8) |
| C4 | 전체 화면일 때 시스템 단축키(⌘Tab, ⌘Space, Ctrl+←/→/↑, ⌘⇧3/4, F3·F4)는 Pro 로, 창 모드·다른 Space 에서는 Air 로. 3·4손가락 제스처는 늘 Air 로 | 통과 | 12-16, 9bae852 를 Apple Development 인증서로 서명해 Air 에 설치하고 손쉬운 사용 권한을 준 뒤 사용자가 확인: 전체 화면에서 단축키가 Pro 로, 3·4손가락 스와이프는 Air 의 Space·미션 컨트롤로, 창 모드에서는 ⌘Tab·⌘Space 가 다시 Air 로. 한/영(Caps Lock·🌐·전체 화면 Ctrl+Space)은 양쪽이 같은 쪽으로 바뀌고, 키를 길게 누르거나 전체 화면을 드나든 뒤 Pro 에 눌린 채 남는 키 없음 |
| C3 | 화면 품질, 지연, 키보드·마우스, 한/영 전환, 여러 모니터 | 부분 | 12-16: Air 에서 원격으로 입력·⌘/⌥/Ctrl 조합(⌘delete, ⌥delete, ⌘A/C, ⌘←/→, Ctrl+A/E, ⌘+스크롤) 정상. 한/영은 처음에 실패 → cd56f70 에서 고침, 다시 확인해 통과. ⌘+스크롤 → a8d6e2e. 다른 와이파이·핫스팟, 여러 모니터(Pro 에 외부 모니터 없음)는 미확인 |

확인하다 알게 된 것 (버그는 아님):

- NetBird 0.85.1 은 지연 연결(lazy connection)이 기본으로 켜져 있어 쓰지 않는 기기는 `Idle` 로 보이고, 접속하는 순간 연결됩니다. 대시보드는 이런 기기를 오프라인이 아니라 '모름'으로 보여 줍니다.
- NetBird 로그인은 기본으로 24시간 뒤 만료됩니다. 상시 호스트는 관리 페이지 → Peers 에서 로그인 만료를 꺼 둡니다 (`netbird status -d` 로 확인).
- Pro 에서 자기 NetBird 주소(`100.x.x.x`)로 접속하면 시간 초과입니다. 그 주소로 가는 패킷이 NetBird 인터페이스로 들어가 되돌아오지 않는 것으로 보이며, Air 에서의 접속과는 관계없습니다.
- ⌘Tab, ⌘Space, Ctrl+←/→, ⌘⇧3/4 는 창 모드에서는 Air 의 macOS 가 먼저 가져가서 원격으로 가지 않습니다. 원격 화면이 전체 화면이고 앞에 있을 때는 원격으로 보냅니다 (C4). 트랙패드 제스처(3·4손가락, 핀치 등)는 일부러 보내지 않습니다. 스크롤만 보냅니다.

- 같은 localhost 세션에서 서명된 호스트가 실제로 화면을 캡처했습니다(3024x1964, 수신 57 fps, 15초 동안 847프레임). 화면 녹화 권한이 서명된 앱에 붙어 있다는 뜻입니다.
- 호스트를 터미널(Claude Code)에서 직접 띄우면 "손쉬운 사용 권한이 없습니다"가 나옵니다. macOS가 이 권한을 띄운 앱(터미널) 기준으로 보기 때문이고, LaunchAgent로 뜬 호스트에서는 경고가 없습니다.

- 철회된 키로 제어 중이던 클라이언트에는 "연결 끊김: failed to fill whole buffer"만 보이고 철회됐다는 이유가 보이지 않습니다. 이유를 보내려면 통신 규약을 바꿔야 해서 그대로 두었습니다.
- 클라이언트 로그에 "연결 끊김:"이 두 번 붙던 것은 5e17a95에서 고쳤습니다.
