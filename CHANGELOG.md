# 변경 내역 / Changelog

## 다음 버전 (mac-only, 미배포)

- 원격 화면이 전체 화면이고 맨 앞에 있으면 ⌘Tab, ⌘Space, Ctrl+←/→, Ctrl+↑, ⌘⇧3/4, 미션 컨트롤·Spotlight 키를 원격 Mac으로 보냅니다. 클라이언트 Mac에 손쉬운 사용 권한이 필요합니다. 트랙패드 3·4손가락 제스처는 늘 클라이언트 Mac이 처리합니다. 끄려면 `system_shortcuts = off`.

- Tailscale 대신 NetBird로 연결합니다. 호스트를 둔 네트워크가 Tailscale 관리 서버를 막아서 바꿨고, Tailscale은 더 이상 지원하지 않습니다.
  - `listen = netbird:47800`: NetBird 주소에서만 접속을 받습니다. NetBird가 연결될 때까지 기다리고, 주소가 바뀌면 다시 엽니다.
  - `allow`의 기기 이름, 활동 기록과 알림의 기기 이름, 대시보드의 다른 기기 목록을 NetBird 기기 목록에서 가져옵니다.
  - 예전 설정의 `listen = tailscale:포트`는 한 번만 `netbird:포트`로 바꾸고 원본을 `.bak`으로 남깁니다.

## 0.6.0-mac (Mac 전용 포크)

- Windows 코드, 설치 파일, 패키징을 걷어내고 macOS 전용으로 정리했습니다.
- `listen = tailscale:47800`: 기본으로 Tailscale 주소에서만 접속을 받습니다. Tailscale이 켜질 때까지 기다리고, 주소가 바뀌면 다시 엽니다.
- `keep_awake = always`: 공유가 켜져 있는 동안 Mac이 잠들지 않습니다 (화면은 꺼질 수 있음).
- 상태 파일을 매초 쓰지 않고, 바뀔 때와 10초마다만 씁니다.

## 0.5.2

첫 공개 버전입니다.

- 화면 언어를 고를 수 있습니다. 한국어, 中文, 日本語, English, Русский, Español, Deutsch, Français 중에서 대시보드 오른쪽 위 지구본 버튼으로 바꾸면 됩니다.
- 밝은 테마가 생겼습니다. 기본은 지금처럼 어두운 테마입니다.
- 누가 원격으로 쓰고 있을 때 공유를 끄면 한 번 더 물어봅니다.
- 윈도우 설치 파일과 포터블 zip을 제공합니다.

First public release.

- Pick your language from the globe button in the dashboard: 한국어, 中文, 日本語, English, Русский, Español, Deutsch or Français.
- New light theme. Dark is still the default.
- Turning sharing off while someone is connected now asks first.
- Windows installer and portable zip.

## 0.5.1

- 공유 중인 기기에서는 다른 기기로 연결하지 않습니다. 두 기기가 서로를 조작하면 화면이 끝없이 겹치기 때문입니다.
- 맥 앱 아이콘이 생겼고, 맥에서 화면을 보내는 속도가 빨라졌습니다.

- A device that's being controlled no longer connects out at the same time, so screens can't end up inside each other.
- Mac app icon, and faster screen sharing on the Mac.

## 0.5.0

- 맥도 공유할 수 있게 됐습니다 (macOS 12.3 이상).

- Macs can now be shared too (macOS 12.3 or later).

## 0.4.0

- 이름을 Miles Desktop으로 바꾸고, 공유와 연결을 대시보드 하나에 모았습니다.

- Renamed to Miles Desktop, with sharing and connecting in one dashboard.
