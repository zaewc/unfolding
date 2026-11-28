# 개발 환경과 빈 앱 실행

> **[확인]** 2026-11-28 #23의 고정 툴체인으로 빈 Rust·Next.js 앱 빌드와 타입·기동 검사를 통과했다.
> **[확인]** 2026-11-28 #24의 Axum API·환경 설정·요청 ID·오류·JSON 로그와 정상 종료를 로컬에서 검증했다.
> 범위: 로컬 골격. 서비스 기능·DB·GitHub 연결·AI 호출·배포 검증은 포함하지 않는다.
> **[미결정]** 실제 데이터 보관·외부 전송 승인은 #101·#99의 경계를 유지한다.

## 선택 근거 — 2026-11-28

**[확인]** 아래 공식 배포 정보와 npm `latest` 메타데이터를 확인해 안정 버전을 선택했다.
버전 고정은 호환성·빌드 검증과 구분한다. 런타임 선택은 #20 소유자 승인을 따른다.

| 도구 | 고정 버전 | 출처 |
| --- | --- | --- |
| Rust | 1.100.1 | [공식 릴리스](https://doc.rust-lang.org/releases.html), `rust-toolchain.toml` |
| Node.js | 26.13.1 LTS | [공식 배포 목록](https://nodejs.org/dist/index.json), `.nvmrc`·root engines |
| pnpm | 12.23.0 | [공식 npm 메타데이터](https://registry.npmjs.org/pnpm/latest), root packageManager |
| Next.js | 16.4.6 | [공식 npm 메타데이터](https://registry.npmjs.org/next/latest) |
| React·React DOM | 19.3.1 | [공식 npm 메타데이터](https://registry.npmjs.org/react/latest) |
| TypeScript | 7.0.2 | [공식 npm 메타데이터](https://registry.npmjs.org/typescript/latest) |

**[확인]** [Next.js 설치 문서](https://nextjs.org/docs/app/getting-started/installation)는
Node.js 최소 20.9를 명시한다. 현재 LTS를 선택했으며 시스템 기본 Node/Rust 버전은 변경하지 않았다.
Rust API에 Axum·Tokio·Serde·tracing/subscriber·UUID, 검사에 tower·serde_json을 추가했다.
Tailwind·Query·SQLx는 해당 구현 이슈에서 도입한다. 의존성 선택·라이선스·크기는 #24/#115 PR에 기록한다.

## 구조

- `apps/web`: Next.js App Router의 최소 앱. `/`는 로컬 SUIT를 사용하는 준비 상태 화면이며 제품 UI는 #27에서 구현한다.
- `crates/app`: Axum API 바이너리와 공통 오류 계약. worker 실행 모드는 #26에서 구현한다.
- `crates/domain`, `crates/adapters`: 도메인·외부 연결의 빈 라이브러리 경계.
- [contracts](../contracts/README.md): 이후 API 계약 위치. 아직 생성기는 없다.

## 실행

**[제안]** `.nvmrc`의 Node 버전과 root packageManager 버전의 pnpm을 준비한 뒤 저장소 루트에서 실행한다.
rustup은 `rust-toolchain.toml`에 고정된 툴체인을 사용한다.

```sh
pnpm install --frozen-lockfile
pnpm build:web
pnpm typecheck
cargo build --workspace --locked
cargo run -p unfolding-app --locked
pnpm dev
```

**[제안]** 웹 개발 서버는 `http://127.0.0.1:3000`에서 확인한다. 외부 폰트·API 키·DB가 필요 없는 골격이다.
새 의존성은 이슈 범위·대안·유지보수·라이선스·크기를 PR에서 검토한다.
lockfile은 함께 갱신한다. PR마다 `app` 워크플로가 Rust(fmt·clippy·test)와 웹(typecheck·build)을 고정 툴체인으로 검사한다.
문서·에이전트 지침만 바뀐 PR은 [ci-changes.sh](../scripts/ci-changes.sh)로 무거운 단계만 건너뛰고 필수 체크는 항상 보고한다.

## #23 로컬 확인 — 2026-11-28

**[확인]** Rust 1.100.1·Node 26.13.1·pnpm 12.23.0에서 workspace 빌드,
Next.js 프로덕션 빌드, `pnpm typecheck`, frozen lockfile 재설치를 통과했다.
Rust 바이너리의 이름 출력과 Next.js `/`의 HTTP 200·텍스트 응답을 확인했다.
의존성 설치 스크립트는 실행하지 않았다. 출처는 #23의 로컬 명령 실행 결과다.

**[확인]** 최초 오프라인 재설치에서는 샌드박스의 캐시 위치 변경으로 패키지를 찾지 못했고,
동시에 시작한 타입 검사·기동도 실패했다. 원래 캐시 권한에서 frozen 설치를 복구한 뒤
타입 검사·기동을 확인했다. Rust 빌드는 통과했지만 로컬 Xcode 캐시 경고가 있었다.
이 결과는 OS 경고 해소나 이미지 최적화·서비스 기능·배포 검증을 뜻하지 않는다.

## 로컬 폰트 — #109

**[확인]** 2026-11-28 사용자 제공 SUIT 9개 OTF를 루트 `fonts/`에서 원본 그대로 사용한다.
`next/font/local`로 본문·UI에 연결하고 코드는 시스템 monospace를 사용한다.
[라이선스](../fonts/OFL.txt)를 함께 보존하며 새 폰트 의존성·외부 다운로드는 추가하지 않았다.
폰트 반영 후 빌드·타입 검사와 HTML/CSS·9개 로컬 폰트 HTTP 제공·원본 해시 검증을 통과했다.
**[미결정]** 브라우저 연결 장애로 실제 렌더·계산 스타일 검수는 #109에서 이어서 확인한다.

## API 실행 — #24

**[확인]** 2026-11-28 `cargo run -p unfolding-app --locked`는 기본 `127.0.0.1:3001`에 바인딩한다.
`UNFOLDING_BIND`로 IP:port, `UNFOLDING_LOG_LEVEL`로 off/error/warn/info/debug/trace를 설정한다.
프로세스 환경만 읽으며 환경 파일을 로드하지 않는다. 잘못된 설정은 이름만 알리고 값은 출력하지 않는다.

```sh
UNFOLDING_BIND=127.0.0.1:3001 cargo run -p unfolding-app --locked
curl http://127.0.0.1:3001/health
```

**[확인]** 2026-11-28 요청 로그는 app target의 JSON event·request_id·method·정적 route·status·elapsed_ms다.
원문 URL·query·본문·헤더는 기록하지 않고 외부 라이브러리 target은 기본 필터에서 제외한다.
헬스체크·404/405·요청 ID·설정·오류 계약 테스트 5개와 targeted Clippy를 통과했다.
실제 프로세스의 HTTP·요청 ID·합성 민감 입력 로그 비노출·SIGTERM 정상 종료도 확인했다.
이 골격은 아직 인증/프로젝트 API를 제공하지 않으며 `/health` 성공은 DB·AI 가용성을 뜻하지 않는다.
