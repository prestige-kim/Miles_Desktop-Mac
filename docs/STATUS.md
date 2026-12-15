# 작업 현황 (mac-only 브랜치)

친구의 [Miles_Desktop](https://github.com/cyanus35/Miles_Desktop)(upstream)을 바탕으로 Mac에서 Mac으로 원격 제어하는 fork입니다.
사용 방식: MacBook Pro M4 Pro(항상 켜 둔 **호스트**) ← MacBook Air M4(**클라이언트**), Tailscale로 연결.

2026-12-15 기준입니다. 아래 내용은 모두 **단위 테스트로만 확인**했고, 두 Mac 사이의 실제 연결은 아직 확인하지 않았습니다.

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

테스트: `cargo test --workspace`는 모두 통과합니다(client 9, common 13, host 39, panel 2). 메뉴 막대 표시 테스트 1개는 화면에 뜨기 때문에 `-- --ignored`로 따로 돌립니다.
`cargo clippy --workspace --all-targets`는 오류 없이 경고 6개를 냅니다. 모두 upstream의 원래 코드에 있는 경고입니다.

## 남은 일

1. **clippy 경고 6개 정리**: `host/src/convert.rs:16`, `host/src/platform/macos/capture.rs:430`, `host/src/platform/macos/encoder.rs:350`, `host/src/types.rs:53`, `panel/src/main.rs:531`.
2. **서명 고정**: Xcode에서 Apple Development 인증서를 만들고 `SIGN_IDENTITY`로 빌드합니다. 다시 빌드해도 권한이 유지되는지 확인합니다. 이 경로는 인증서가 없어 아직 돌려 보지 못했습니다.
3. **실기기 확인**: 아래 체크리스트.
4. **MacBook Air 쪽 안내**: 빌드, 설치, 첫 연결, 기기별 키 입력을 단계별로 정리.
5. **커밋 작성자 이메일**: 현재 컴퓨터 이름(`….local`)이라 GitHub 계정과 연결되지 않습니다. 공개 저장소에 올리기 전에 정합니다.
6. **배포 방식 결정**: 내 GitHub 저장소로 올릴지, upstream에 PR을 보낼지.

## 실기기 확인 체크리스트

호스트(MacBook Pro):

- [ ] Tailscale 설치·로그인 뒤 `tailscale ip -4` 주소로 listen 하는지 (`lsof -iTCP:47800 -sTCP:LISTEN`)
- [ ] 예전 설정에 `listen = 0.0.0.0:47800`을 넣고 시작하면 경고와 함께 한 번만 이전되고 `.bak`(0600)이 생기는지
- [ ] `allow =`에 없는 기기가 핸드셰이크 전에 끊기고 활동 기록에 남는지
- [ ] 잘못된 키를 반복하면 IP별 제한, 그다음 전체 잠금(5분)이 걸리고 활동 기록에 한 번만 남는지
- [ ] 직접 정한 15자 키면 시작을 거부하고 대시보드에 이유가 보이는지
- [ ] `Miles_Desktop_Host.conf`, `host-keys.conf`, `.bak`이 모두 0600인지, 권한을 644로 바꿔 두면 시작할 때 고치는지
- [ ] `--new-key`가 `key =` 줄만 바꾸는지 (`keyframe` 등은 그대로)
- [ ] 대시보드에서 기기별 키 추가 → 그 키로 Air에서 연결 → 철회하면 1초 안에 끊기는지
- [ ] 세션 시작·끝 알림이 실제로 뜨는지 (처음에 "스크립트 편집기" 알림 허용을 물을 수 있음)
- [ ] 세션 중 메뉴 막대 표시가 뜨고, 끝나거나 호스트를 강제 종료하면 5초 안에 사라지는지
- [ ] `SIGN_IDENTITY` 빌드 뒤 다시 빌드해도 화면 녹화·손쉬운 사용 권한이 유지되는지
- [ ] 로그아웃이나 재부팅 뒤 LaunchAgent로 호스트가 다시 뜨는지, 화면이 잠겨 있을 때도 연결되는지

클라이언트(MacBook Air):

- [ ] 1Password 같은 비밀번호 관리자에서 복사한 항목이 호스트로 넘어가지 않는지, 일반 텍스트는 양쪽으로 오가는지
- [ ] 기본 키와 기기별 키 모두로 연결되는지
- [ ] 화면 품질, 지연, 키보드·마우스 입력, 한/영 전환, 여러 모니터

결과는 이 문서에 통과, 실패, 미확인으로 기록하고, 고친 내용은 커밋 단위로 남깁니다.
