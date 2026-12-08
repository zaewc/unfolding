# GitHub App 등록과 최소 권한

> **[제안]** 저장소 읽기 연결용 GitHub App의 권한·이벤트·환경 분리·개인 키 보관·수동 등록 절차를 고정한다.
> 범위: 등록 사양과 설정 이름. 실제 App 등록·설치 토큰 발급 코드는 포함하지 않는다.
> **[확인]** 권한·이벤트 목록은 [보안과 개인정보 정책](security-and-privacy.md)(#17 채택)과 같다. 확인일 2026-11-30.
> **[확인]** 2026-11-30 개발 App `unfolding-dev`가 등록되어 있음을 소유자가 보낸 설정 화면 스크린샷으로 확인했다. 운영 App `unfolding`은 아직 확인하지 못했다.

## 권한과 이벤트

| 항목 | 값 | 근거 |
| --- | --- | --- |
| Repository permission: Contents | **Read-only** | 트리·blob 수집(`git/trees`, `git/blobs`, `contents`) |
| Repository permission: Metadata | **Read-only** | 저장소 기본 정보 |
| 그 외 모든 권한 | **No access** | 추가 권한은 기능 이슈별 근거로 검토 |
| 구독 이벤트 | `push` | 변경 감지 |
| 기본 수신 이벤트 | `installation`, `installation_repositories` | 설치·선택 저장소 변경, 권한 회수 |
| 설치 대상 | 선택한 저장소만(Only select repositories) 안내 | 최소 노출 |
| 사용자 인증(OAuth) | 로그인과 연결 시 짧은 재인증에 사용, 사용자 토큰 저장 없음 | **[확인]** 2026-12-01 [#31 소유자 승인](https://github.com/zaewc/unfolding/issues/31#issuecomment-7306057708)으로 로그인 전용 범위를 확장 |

**[확인]** 2026-11-30 [REST 권한 표](https://docs.github.com/en/rest/overview/permissions-required-for-github-apps)는
Contents: read가 파일/디렉터리 내용, git blobs·trees·commits·refs, 커밋·브랜치·compare, 아카이브 조회를 허용한다고 나열한다.

**[확인]** 2026-11-30 [webhook 이벤트 문서](https://docs.github.com/en/webhooks/webhook-events-and-payloads)는
`installation`·`installation_repositories`를 "모든 GitHub App이 기본 수신하며 수동 구독할 수 없다"고 설명한다.

**[확인]** 2026-11-30 [권한 선택 문서](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/choosing-permissions-for-a-github-app)는
"GitHub Apps don't have any permissions by default"라고 하며 이벤트별 필요 권한은 webhook 문서를 보라고 안내한다.

**[확인]** 2026-11-30 소유자가 개발 App `unfolding-dev`에서 직접 확인해 알렸다(스크린샷은 일부만 공유됨).
- Contents: Read-only 선택, Metadata: Read-only 확인.
- Webhook을 Active로 켠 뒤 Subscribe to events 섹션이 나타났고 `push`를 구독했다. 이벤트 섹션이 안 보인 원인은 Webhook이 꺼져 있었기 때문이었다.
- 테스트 저장소에 설치한 뒤 `installation` 이벤트 delivery가 도착했다.

**[확인]** 위 항목은 소유자 보고이며 공식 문서나 API로 재검증하지 않았다. Metadata가 모든 App에 자동 부여되는지는 이 한 번의 관찰로 일반화하지 않는다.
**[미결정]** `push` delivery 실제 도착과 서버의 서명 검증 통과 확인(개발 webhook 주소 연결 후), 운영 App `unfolding` 등록.

## 개발/운영 App 분리

**[제안]** App을 둘로 나눈다. 같은 App을 공유하지 않는다.

| | 개발 | 운영 |
| --- | --- | --- |
| 이름 | `unfolding-dev` | `unfolding` |
| 소유 | 소유자 개인 계정 | 소유자 개인 계정(조직 이전은 [미결정]) |
| 설치 범위 | 테스트용 저장소만 | 사용자가 선택한 저장소 |
| Webhook URL | 개발 터널 등 임시 HTTPS 주소 | 운영 API의 webhook 경로 |
| Webhook secret·개인 키 | 개발 전용, 운영과 값 공유 금지 | 운영 전용 |
| 실제 비공개 코드 | 사용하지 않음 | #101·#99 승인 전까지 연결 금지 |

**[확인]** 2026-11-30 webhook 수신·서명 검증은 `crates/app/src/webhook.rs`에 구현돼 있고 비밀은
`UNFOLDING_GITHUB_WEBHOOK_SECRET`으로 읽는다(`crates/app/src/config.rs`).

## 개인 키 보관

**[확인]** 2026-11-30 [개인 키 관리 문서](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/managing-private-keys-for-github-apps)는
키가 PEM으로 한 번 내려받으며 GitHub는 공개키만 보관하고, App당 최대 25개이며 만료되지 않고 수동 폐기해야 하며,
키 보관소(서명 전용)가 권장되고 환경 변수는 환경에 접근하는 누구나 읽을 수 있어 더 약하며,
코드에 하드코딩하지 말라고 설명한다.

**[제안]**
- 개인 키 파일은 저장소·로그·이슈·PR·작업 payload에 넣지 않는다. 참조는 이름으로만 한다.
- 운영: 배포 환경의 시크릿 저장소에 보관한다. 가능하면 서명 전용 키 보관소로 옮긴다([미결정], 호스팅 선택 후).
- 개발: 개발자 로컬의 저장소 밖 경로에 두고 파일 권한을 소유자 전용으로 제한한다.
- 회전: 새 키 추가 → 배포 → 이전 키 삭제 순으로 무중단 교체한다. 유출 의심 시 즉시 삭제한다.
- 설치 토큰은 개인 키로 서명한 JWT로 요청하며 저장하지 않고 호출 직전에 발급한다. **[확인]** 2026-11-30 [JWT 문서](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-a-json-web-token-jwt-for-a-github-app): RS256, `iat`은 60초 과거, `exp`는 현재부터 10분 이내. 설치 토큰은 발급 1시간 후 만료(REST 문서).

## 코드가 읽을 설정 이름

| 이름 | 상태 | 용도 |
| --- | --- | --- |
| `UNFOLDING_GITHUB_WEBHOOK_SECRET` | 구현됨 | webhook 서명 검증 |
| `UNFOLDING_GITHUB_APP_ID` | [제안] | App ID(비밀 아님) |
| `UNFOLDING_GITHUB_APP_PRIVATE_KEY_PATH` | [제안] | 개인 키 PEM 파일 경로. 키 내용을 환경 변수로 직접 넣지 않는다 |
| `UNFOLDING_GITHUB_APP_SLUG` | 구현됨(#282 A) | 설치 URL의 App slug. 개발 값 `unfolding-dev`. 없으면 설치·setup route를 열지 않는다 |
| `UNFOLDING_GITHUB_REAUTHORIZE_URI` | 구현됨(#282 A) | 연결 시 재인증 callback URL. 기본 `http://127.0.0.1:3001/integrations/github/reauthorize`. App의 callback URL에 함께 등록해야 한다 |

**[확인]** 2026-11-30 `UNFOLDING_GITHUB_APP_ID`·`UNFOLDING_GITHUB_APP_PRIVATE_KEY_PATH`는 `crates/adapters/src/github_installation_token.rs`가 읽는다. 둘 다 없으면 기능 꺼짐, 하나만 있으면 오류다.

**[확인]** 2026-12-08 `crates/app/src/main.rs` 기준 앱은 저장소 목록(#284)·Project 생성(#286)에 이 설치 토큰을 연결했다. 사용자 OAuth 토큰은 저장하지 않는다(#34, `contracts/github-projects.md` #34 절).

## 소유자 수동 등록 절차

**[제안]** GitHub > Settings > Developer settings > GitHub Apps > New GitHub App에서 개발 App부터 만든다.

1. 이름 `unfolding-dev`, Homepage URL 입력.
2. Webhook: Active, URL은 개발 webhook 주소, Secret은 새로 생성한 무작위 값(채팅·이슈에 붙이지 않는다).
3. Repository permissions: Contents = Read-only, Metadata = Read-only. 나머지는 No access.
4. Subscribe to events: Push 선택. **[확인]** 이 섹션은 2번에서 Webhook을 Active로 켠 뒤에 나타난다(2026-11-30 소유자 확인).
5. Where can this app be installed: 개발은 Only on this account.
6. 생성 후 App ID를 기록하고 Credentials > Key pairs > New key로 PEM을 받아 위 보관 규칙대로 저장한다.
7. 테스트 저장소 한 곳에만 설치하고 `installation` 이벤트 delivery가 도착하는지 Advanced 탭에서 확인한다.
8. 같은 방식으로 운영 App(`unfolding`)을 만들되 #101·#99 승인 전에는 실제 사용자 저장소를 연결하지 않는다.
9. 완료 후 App ID·권한 화면 확인 결과·확인일을 이 문서에 기록한다(키와 secret 값은 기록 금지).
