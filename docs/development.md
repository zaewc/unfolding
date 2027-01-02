# 개발 환경과 빈 앱 실행

> **[확인]** 2026-11-28 #23의 고정 툴체인으로 빈 Rust·Next.js 앱 빌드와 타입·기동 검사를 통과했다.
> **[확인]** 2026-11-28 #24의 Axum API·환경 설정·요청 ID·오류·JSON 로그와 정상 종료를 로컬에서 검증했다.
> 범위: 개발 환경과 로컬 실행·검증 기록(툴체인, API, DB·작업 큐·세션, GitHub 로그인, 합성 소스 수집 HTTP, 웹 로그인 화면, 웹훅 수신, 웹 린트, 커밋 훅, 접근성 자동 검사).
> 저장소 연결·분석·AI 호출·배포 검증은 포함하지 않는다.
> **[확인]** #99는 2026-12-07 조건부 승인됐다(마스킹된 발췌만). **[확인]** 2026-12-07 소유자가 남은 확인 항목(답변 출처·처리 지역/백업·법률 검토)을 확인하고 #99를 닫았다([#99 종료 코멘트](https://github.com/zaewc/unfolding/issues/99#issuecomment-7479514602)). 확인 내용은 저장소에 기록되지 않았다. #101의 경계는 유지한다.

## 로컬 실행 요약 — #157

**[확인]** 2026-11-29 아래 명령은 이 문서의 아래 절과 실제 실행에서 쓴 것이다. `brew` 설치 줄만 **[제안]**이다.

```bash
# 1회: 도구와 DB
rustup show                                        # rust-toolchain.toml의 1.100.1을 받는다
brew install postgresql@15 && brew services start postgresql@15   # [제안] 이미 있으면 생략
createdb unfolding

# 터미널마다: 환경 변수는 .env.local에서 읽는다 (아래 설명)
set -a; source .env.local; set +a

# API (http://127.0.0.1:3001)
cargo run -p unfolding-adapters --example migrate   # 새 마이그레이션이 생길 때마다
cargo run -p unfolding-app --locked
cargo run -p unfolding-app --locked -- worker        # 작업 큐를 쓸 때만, 별도 터미널

# 웹 (http://127.0.0.1:3000), 별도 터미널
nvm install && nvm use && pnpm install --frozen-lockfile && pnpm dev
```

**[확인]** 2026-12-16 위 세 터미널을 한 번에 띄우려면 `pnpm dev:all`을 쓴다([scripts/dev.sh](../scripts/dev.sh)). `.env.local`을 `KEY=VALUE` 데이터로 읽고(값을 출력하지도, 셸로 실행하지도 않는다), `UNFOLDING_DATABASE_URL`·`UNFOLDING_GITHUB_CLIENT_ID`·`UNFOLDING_GITHUB_CLIENT_SECRET`의 존재, PostgreSQL(5432), 포트 3000·3001을 확인한 뒤 마이그레이션을 적용하고 API와 웹을 로그 접두어(`[api]`, `[web]`)와 함께 실행한다. 종료(Ctrl+C)하면 이 스크립트가 띄운 프로세스만 멈춘다. `--worker`는 작업 워커를 함께, `--check`는 설정만 확인한다. PostgreSQL은 미리 켜 두어야 한다. 빌드는 커밋된 `.sqlx` 캐시로 하므로(`SQLX_OFFLINE=true`, CI와 같다) 컴파일에는 DB가 필요 없다. 접속 문자열의 `<user>` 같은 자리표시자는 시작 전에 거부한다. API가 요구하는 `UNFOLDING_CREDENTIAL_KEYS`·`UNFOLDING_CREDENTIAL_PRIMARY_KEY_ID`가 없으면 개발용 임시 키를 `.dev/credential-key`(gitignore, 값은 출력하지 않음)에 한 번 만들어 재사용한다. 직접 둘 다 설정하면 그 값을 쓴다. 한쪽만 설정하면 이름을 알리고 멈춘다. 종료할 때는 띄운 프로세스와 그 자식(cargo·next)까지 정리한다. 시작할 때 GitHub 기능(로그인, 설치·저장소 연결, 저장소 목록·프로젝트 생성, 웹훅)별로 켜짐/꺼짐과 빠진 변수 이름을 보여 준다. 설치 시작은 `UNFOLDING_GITHUB_APP_SLUG`·`UNFOLDING_GITHUB_APP_ID`·`UNFOLDING_GITHUB_ENVIRONMENT`가 모두 있어야 켜지고, 저장소 목록·프로젝트 생성은 App ID와 `UNFOLDING_GITHUB_APP_PRIVATE_KEY_PATH`가 있어야 켜진다. 꺼진 기능의 경로는 404이고 웹에는 "연결을 시작할 수 없습니다"로 보인다.

`.env.local`은 저장소 루트에 직접 만든다. `.gitignore`의 `.env.*`가 커밋을 막는다(`.env.example`만 허용).
값은 `KEY=value` 한 줄씩이며 공백·`#`이 있으면 따옴표로 감싼다.

```
UNFOLDING_DATABASE_URL=postgres://<user>@127.0.0.1:5432/unfolding
DATABASE_URL=postgres://<user>@127.0.0.1:5432/unfolding
UNFOLDING_GITHUB_CLIENT_ID=<GitHub App의 Client ID>
UNFOLDING_GITHUB_CLIENT_SECRET=<시크릿>
```

API는 `.env`를 자동으로 읽지 않는다(로더 의존성 없음). 위 `set -a; source` 한 줄이 파일의 값을 환경 변수로 올린다.
**[확인]** 2026-11-29 임시 파일로 이 쉘 동작(일반 값·따옴표 값 적용, 변수 export)을 zsh에서 확인했다. 시크릿 값은 저장소와 채팅에 두지 않는다.
`DATABASE_URL`은 sqlx 컴파일 검사용이다. 접속 호스트는 `localhost`가 아니라 `127.0.0.1`로 통일한다(GitHub 콜백 주소와 쿠키 도메인).

## 선택 근거 — 2026-11-28

**[확인]** 아래 공식 배포 정보와 npm `latest` 메타데이터를 확인해 안정 버전을 선택했다.
버전 고정은 호환성·빌드 검증과 구분한다. 런타임 선택은 #20 소유자 승인을 따른다.

| 도구 | 고정 버전 | 출처 |
| --- | --- | --- |
| Rust | 1.100.1 | [공식 릴리스](https://doc.rust-lang.org/releases.html), `rust-toolchain.toml` |
| Node.js | 26.13.1 LTS(개발·CI 고정, root engines는 `>=26.13.1 <27`) | [공식 배포 목록](https://nodejs.org/dist/index.json), `.nvmrc`·root engines |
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

## 데이터베이스 — #25

**[확인]** 2026-11-28 [SQLx 0.9.1](https://crates.io/crates/sqlx/0.9.1)(MIT OR Apache-2.0, crates.io 최신 안정)과 PostgreSQL을 쓴다.
테스트 런타임 tokio는 API와 같은 1.54.1을 dev-dependency로 쓴다.
마이그레이션은 `crates/adapters/migrations/`에 두고 `unfolding_adapters::db::MIGRATOR`로 바이너리에 포함한다.
최소 테이블은 `users`(서비스 로그인 식별자만)와 `sessions`(쿠키 토큰의 32바이트 해시만, 원문 미저장)다.
**[제안]** `sessions`는 도메인 엔티티가 아닌 인증 인프라 테이블이며 [보안 문서](architecture/security-and-privacy.md)의 서버 세션 규칙을 따른다. 세션 발급·검증은 #28에서 구현한다.
GitHub 계정·자격 증명 참조는 도메인 모델대로 Integration 이슈에서 추가한다.

**[제안]** 테스트 DB 전략: `#[sqlx::test]`가 `DATABASE_URL` 서버에 테스트마다 새 DB를 만들고 마이그레이션을 적용한 뒤 지운다.
쿼리는 컴파일 타임 검사 매크로를 쓰고, DB 없이 빌드하도록 `.sqlx/` 메타데이터를 커밋한다.
CI는 `SQLX_OFFLINE=true`로 컴파일하고 `postgres:18.7-alpine` 서비스로 테스트한 뒤
서비스와 같은 `db::migrate` 경로(예제 `migrate`)로 마이그레이션을 적용하고 [sqlx-prepare.sh](../scripts/sqlx-prepare.sh) `--check`로 메타데이터가 스키마와 맞는지 확인한다(sqlx-cli 불필요).

```sh
export DATABASE_URL=postgres://postgres@127.0.0.1:5432/unfolding   # 로컬 PostgreSQL
cargo test -p unfolding-adapters                                      # 마이그레이션·제약 테스트
cargo run -p unfolding-adapters --example migrate                     # 마이그레이션 적용 (UNFOLDING_DATABASE_URL, 없으면 DATABASE_URL)
scripts/sqlx-prepare.sh                                               # 쿼리·스키마 변경 후 .sqlx/ 갱신
```

**[확인]** 2026-11-28 로컬 PostgreSQL 15에서 예제 `migrate`의 적용·재실행, 마이그레이션·토큰 해시 유일성·크기·만료 제약·사용자 삭제 시 세션 삭제 테스트 4개,
DB 없는 오프라인 clippy, 메타데이터 `--check`(오래된 파일 주입 시 실패 포함)를 통과했다.
**[미결정]** 운영 DB 버전·TLS 연결(현재 TLS 기능 미포함)·API 기동 시 마이그레이션 실행 방식은 배포·#26/#28에서 정한다.

## 작업 큐 — #26

**[확인]** 2026-11-29 #40, [jobs.rs](../crates/adapters/src/jobs.rs)와 `tests/jobs.rs`: 핸들러가 `JobError.wait`를 돌려주면 `jobs::defer`가 시도 횟수를 되돌리고 그 시간 뒤에 다시 실행한다. job 생성 후 `Settings.max_wait`(기본 72시간)가 지나면 실패로 끝낸다.

**[확인]** 2026-11-28 `jobs` 테이블과 `unfolding_adapters::jobs`가 [시스템 개요](architecture/system-overview.md)의 작업 계약을 구현한다.
claim은 `FOR UPDATE SKIP LOCKED`의 짧은 트랜잭션이며 작업 중에는 잠금을 잡지 않는다.
claim마다 `fence`가 증가하고 heartbeat·완료·실패는 받은 fence가 현재 값일 때만 반영된다.
lease가 만료되면 남은 시도 안에서 다시 claim되고, 이전 워커는 결과를 게시하지 못한다.
재시도는 지연(backoff) 후 `queued`, 시도 소진·재시도 불가는 `failed`(데드레터)다.
`dedupe_key`는 같은 kind의 queued·running·succeeded 작업이 있으면 enqueue를 무시하고, failed·cancelled 뒤에는 다시 허용한다.

**[확인]** 2026-11-28 로컬 PostgreSQL 15에서 8개 동시 워커·20개 작업의 중복 claim 없음, 만료 후 재claim과 이전 fence 거부,
재시도·데드레터, 취소, 우선순위, dedupe 테스트 8개를 통과했다. 동시성 테스트는 20회 반복에서 실패 0회였다.
작업 자체는 lease 만료 시 두 번 실행될 수 있으므로 핸들러는 게시를 멱등으로 하고 fence를 확인한다.

**[제안]** 새 마이그레이션은 그 테이블을 쓰는 쿼리를 작성하기 전에 `--example migrate`로 로컬 DB에 먼저 적용한다.
쿼리 매크로가 컴파일 시점에 DB를 검사하므로, 순서가 바뀌면 예제 자체가 컴파일되지 않는다.

**[확인]** 2026-11-28 같은 바이너리의 `worker` 모드가 등록된 kind의 작업을 한 번에 하나씩 실행한다.
작업 중 heartbeat로 lease를 연장하고, 취소 요청·lease 상실 시 핸들러를 중단하며 결과를 게시하지 않는다.
실패는 지수 backoff(기본 5초부터 최대 15분)로 재시도한다. 로그는 job id·kind·attempt·오류 코드만 남기고 payload는 남기지 않는다.
마이그레이션은 배포 단계에서 적용하며 API·워커가 암묵적으로 실행하지 않는다.

```sh
UNFOLDING_DATABASE_URL=postgres://... cargo run -p unfolding-app --locked -- worker   # api가 기본 모드
```

**[미결정]** 현재 등록된 작업 kind는 없다. 분석·레슨 생성 kind는 해당 이슈에서 등록한다.

## 세션 — #28

**[확인]** 2026-11-28 `unfolding_adapters::sessions`가 서버 세션 저장을 구현한다. 쿠키에는 32바이트 무작위 토큰(URL-safe base64)만 담고,
DB에는 SHA-256 해시만 저장한다. 토큰 원문은 발급 시 한 번만 반환된다. 무작위 값은 OS 난수(`getrandom`)에서 만든다.
세션은 절대 만료(기본 30일), 유휴 만료(기본 7일), 폐기 중 하나로 끝난다. `validate`는 유효할 때만 마지막 방문 시각을 갱신한다.
`rotate`는 한 트랜잭션에서 옛 토큰을 폐기하고 새 토큰을 발급하므로 옛 토큰은 즉시 무효이고 다시 회전할 수 없다.
`revoke_all`은 한 사용자의 모든 세션을 끝내며 연결 해제·삭제 시 쓴다.

**[확인]** 2026-11-28 로컬 PostgreSQL 15에서 해시만 저장됨, 폐기·만료·유휴 거부, 방문 시각 갱신, 회전 후 옛 토큰 거부,
다른 사용자 세션 무영향, 죽은 세션 정리 테스트 6개와 토큰 단위 테스트를 통과했다.

**[제안]** 다음 순서: 로그인 콜백(`state` 검증·일회성 처리, #28 이어서) → 쿠키 설정(HttpOnly·Secure·SameSite)과 CSRF → 웹 연결.
**[확인]** 로컬 개발용 GitHub App 등록 정보는 #28 코멘트에 있다(공개 Client ID와 콜백 URL만). 시크릿과 개인 키는 저장소 밖에서 관리한다.

## GitHub 로그인 클라이언트 — #28

**[확인]** 2026-11-28 `unfolding_adapters::github_oauth`는 GitHub App 사용자 인증의 세 호출을 감싼다:
브라우저를 보낼 authorize URL 생성(`state` 포함), 콜백 `code`를 사용자 토큰으로 교환, `/user`로 숫자 id와 login 조회.
토큰은 `/user` 한 번 호출에만 쓰고 저장하지 않는다. 저장소 접근은 별도 이슈의 설치 토큰이 맡는다.
`client_secret`은 `Debug`·오류·URL 어디에도 나오지 않는다. 요청은 10초 제한이고 리다이렉트를 따르지 않는다.
GitHub는 잘못되거나 재사용된 `code`를 200과 `error` 필드로 응답할 수 있어 이를 거절로 처리하고, 빈 토큰도 거절한다.

**[확인]** 2026-11-28 로컬 가짜 GitHub 서버로 요청 형식(client_id·secret·code·redirect_uri 폼, Bearer·Accept 헤더),
정상 흐름, 200 오류 응답, 빈 토큰, 5xx·401, 연결 불가를 검증했고 오류 문자열에 시크릿·토큰이 없음을 확인했다.
**[미결정]** 실제 GitHub와의 호출은 아직 검증하지 않았다. 시크릿이 설정된 뒤 콜백 라우트 PR에서 로컬로 확인한다.

## GitHub 계정 연결 — #28

**[확인]** 2026-11-28 `github_identities`는 GitHub의 불변 숫자 id로 서비스 사용자를 찾는다. 이메일·login으로는 매칭하지 않는다
(login은 바뀌거나 다른 계정이 가져갈 수 있고, 설계 문서는 이메일 일치만으로 계정을 합치지 않는다고 정한다).
login은 표시용이라 로그인마다 갱신한다. GitHub 토큰은 저장하지 않으며 사용자 삭제 시 연결도 함께 삭제된다.
`identities::user_for_github`는 최초 로그인 때 사용자를 만들고, 같은 계정의 동시 최초 로그인이 와도 사용자 한 명만 남긴다(충돌 시 만든 사용자는 롤백).
**[제안]** 저장소 접근(설치)용 Integration은 이 테이블이 아니라 GitHub 이슈들에서 별도 테이블로 추가한다.

**[확인]** 2026-11-28 로컬 PostgreSQL 15에서 최초 생성·재사용, login 변경, 같은 login의 다른 계정 분리, 12개 동시 최초 로그인(15회 반복 실패 0, 고아 사용자 0), 삭제 cascade 테스트 5개를 통과했다.

## 로그인 라우트 — #28

**[확인]** 2026-11-28 API에 GitHub 로그인이 연결됐다. `UNFOLDING_GITHUB_CLIENT_ID`·`UNFOLDING_GITHUB_CLIENT_SECRET`·`UNFOLDING_DATABASE_URL`이
모두 있을 때만 인증 라우트가 켜지며(`auth_routes_enabled`), 한 가지만 설정하면 시작을 거부하고 아무것도 없으면 인증 없이 기동한다(`auth_routes_disabled`).
ID·시크릿 쌍 검증은 단위 테스트가 확인하고, 데이터베이스 URL 누락 시 거부와 비활성 기동은 자동 테스트 없이 아래 수동 확인으로만 확인했다.

| 경로 | 동작 |
| --- | --- |
| `GET /auth/github/login` | 무작위 `state`를 짧은(10분) HttpOnly 쿠키로 두고 GitHub로 리다이렉트 |
| `GET /auth/github/callback` | `state` 쿠키와 쿼리를 상수 시간 비교 → code 교환 → `/user` 조회 → 사용자 확정 → 기존 세션 폐기(실패하면 로그인 거부) → **항상 새 세션 발급** → 웹으로 리다이렉트. 실패는 JSON 대신 웹 `/?login=<원인>`으로 303 리다이렉트(원인: `cancelled` 사용자 취소·`invalid` state 불일치/code 없음/잘못된 쿼리·`rejected` GitHub의 code 거절·`unavailable` GitHub 또는 저장소 오류). 위조 callback은 `cancelled`를 주장할 수 없도록 state를 먼저 검사하고, 모든 경우에 state 쿠키를 만료시킨다 |
| `GET /auth/session` | 쿠키의 세션이 유효하면 `{user_id, login}`(`login`은 표시용이며 식별자가 아님), 아니면 401 |
| `POST /auth/logout` | `Origin`이 `UNFOLDING_WEB_ORIGIN`과 정확히 같을 때만 세션 폐기, 아니면 403 |
| `GET /ai/spend` | `UNFOLDING_OPERATOR_GITHUB_IDS`에 든 운영자에게만 기간별 AI 사용액, 그 밖에는 404([#461](#ai-사용액-운영자-보기--461)) |
| `GET /operator/ai-provider-deletions?status=…`, `POST …/{id}/requested`, `POST …/{id}/resolved` | 같은 운영자에게만 AI 공급자 삭제 요청 목록과 처리 기록, 그 밖에는 404. 쓰기는 `Origin`도 검사한다([#587](security/developer-data-privacy.md#운영자-처리-경로-587)) |
| `GET /me/ai-provider-deletions` | 로그인한 본인의 AI 공급자 삭제 요청 상태·결과·시각, 세션이 없으면 401([계약](../contracts/ai-provider-deletions.md), #587). 운영자 설정과 관계없이 열린다 |

동의 기록(#252)은 같은 조건(GitHub 로그인 설정)에서 로그인한 본인 것만 다룬다. **[제안]** 쓰기는 `Origin` 검사를 거친다.

| 경로 | 동작 |
| --- | --- |
| `GET /consents` | 항목 5개(`storage`·`analysis`·`ai_text`·`ai_image`·`ai_code`)의 현재 상태, `usable`(지금 쓸 수 있음), `available`(동의와 관계없이 서버 스위치가 열려 있음, #631), 철회 generation. `storage`에는 두 확인의 존재 여부(`third_party_attested`·`age_14_plus_attested`, 불리언만), `ai_code`에는 `age_14_plus_attested`만 |
| `POST /consents/{item}/grant` | 본문 `{scope, notice_version}`. 선행 항목이 없으면 400. `ai_text`·`ai_image`·`ai_code`는 아래 플래그가 꺼져 있으면 403. `ai_code`(저장소 코드 전송, #629)는 선행 항목이 없고 `age_14_plus_confirmed: true`가 필요하다. `storage`는 `third_party_attested: true`와 `age_14_plus_confirmed: true`도 필요하고 하나라도 없거나 거짓이면 400 `attestation_required`(#304; 알 수 없는 필드는 거절, 생년월일·나이는 받지 않음) |
| `POST /consents/{item}/withdraw` | 즉시 철회(뒤따르는 항목도 함께), generation 증가. `ai_code`와 문서 항목은 서로 영향을 주지 않는다 |

`UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED`(`true`/`false`, 기본 `false`)가 꺼져 있으면 기록이 있어도 C3·C4와 `ai_code`는 항상 사용 불가다. **[확인]** 2026-12-07 #99 소유자 조건부 승인(마스킹된 발췌만, 문서 개인정보 제외)이 기록됐다. 같은 날 소유자가 답변 출처·처리 지역/백업·법률 검토를 확인하고 #99를 닫았다([#99 종료 코멘트](https://github.com/zaewc/unfolding/issues/99#issuecomment-7479514602); 세부는 저장소에 기록되지 않았다). 승인 범위는 그대로이고 공급자 사본은 삭제를 약속하지 않는다. 기본값은 `false`이며 환경별로 소유자가 켠다. 플래그를 켜도 문서 개인정보·이미지(C4)는 승인 범위 밖이라 사용하지 않는다. **[확인]** 2026-12-08 #369: C4는 별도 스위치 `UNFOLDING_EXTERNAL_IMAGE_TRANSFER_ENABLED`(기본 `false`)가 켜지고 위 플래그도 켜져 있을 때만 부여·사용할 수 있다(출처: `crates/domain/src/consent.rs` `Gate::allows`, `crates/app/src/consent.rs` 부여 403, 각 테스트). **[제안]** 이 스위치는 이미지 전송 승인이 기록되기 전에는 켜지 않는다.

`UNFOLDING_ANALYSIS_ENABLED`(`true`/`false`, 기본 `false`)를 켜야 분석 시작 route(`POST /projects/{project_id}/analysis`, #608)가 열린다. **[확인]** 2026-12-24 worker는 아직 이 job을 처리하지 않는다(#609). AI를 쓰지 않아도 분석 결과가 저장되므로, 실제 저장소에서는 보관 법률 검토(#101)가 끝나기 전에 켜지 않는다. 외부 전송 스위치와는 별개다.

쿠키는 HttpOnly·SameSite=Lax이고 웹 origin이 https이면 Secure가 붙는다(콜백은 github.com에서 오는 최상위 GET이라 Lax로 충분하다).
`state` 쿠키는 성공·state 불일치·GitHub 거절·잘못된 쿼리(중복 파라미터 포함)를 가리지 않고 콜백이 한 번 처리되면 만료시킨다. 응답은 `no-store`다.
오류 응답과 로그에는 code·state·토큰·시크릿이 없다(콜백은 정적 라우트 이름만 기록).

**[확인]** 2026-11-28(콜백 실패 부분은 2026-11-29 #141로 갱신) 가짜 GitHub와 실제 DB로 10개 시나리오를 통합 테스트했다: 전체 로그인(쿠키 속성·사용자 생성·세션 조회),
https origin에서 state·세션·로그아웃 쿠키 모두 Secure, 잘못된 state 4종이 GitHub를 호출하지 않음(호출 0회·세션 0개),
중복 파라미터 쿼리·state 불일치·거절된 code의 `?login=` 리다이렉트와 state 만료·세션 쿠키 없음, 사용자 취소(`access_denied`)와 그 외 GitHub 오류 구분 및 위조 state의 취소 주장 차단,
재로그인 시 옛 세션 무효·새 토큰·사용자 1명, 쿠키 없는 세션 조회 401, 다른 Origin·Origin 없음의 로그아웃 403과 상태 불변, 헬스 경로의 요청 ID 유지.
**[확인]** 2026-11-28 수동 확인(자동 테스트 아님): 실제 프로세스를 가짜 시크릿으로 띄워 로그인 리다이렉트(실제 Client ID, 콜백 URL, 쿠키)·위조 콜백 400(2026-11-29 #141로 `/?login=invalid` 303 리다이렉트로 대체됨)·세션 없는 조회 401·다른 Origin 로그아웃 403,
로그 파일에서 시크릿·state·code 문자열 0건(`grep -c`), ID만 설정·데이터베이스 URL 없는 설정의 시작 거부와 메시지를 확인했다.
**[미결정]** 기존 세션 폐기가 DB 오류로 실패하는 경로는 오류 주입 수단이 없어 테스트하지 않았다.

**[미결정]** 실제 GitHub와의 왕복(승인 → 콜백 → 세션)은 아직 검증하지 않았다. client secret을 로컬 환경 변수로만 설정해 직접 확인해야 한다:

```sh
export UNFOLDING_DATABASE_URL=postgres://postgres@127.0.0.1:5432/unfolding
export UNFOLDING_GITHUB_CLIENT_ID=<앱의 Client ID>
export UNFOLDING_GITHUB_CLIENT_SECRET=<저장소 밖에서 관리하는 값>
cargo run -p unfolding-adapters --example migrate && cargo run -p unfolding-app --locked
# 브라우저에서 http://127.0.0.1:3001/auth/github/login
```

**[미결정]** CSRF는 `Origin` 검사와 SameSite=Lax 조합이며 이후 상태 변경 API도 같은 검사를 적용해야 한다. 웹 화면은 아래 #136 절을 따른다.

## 웹 로그인 화면과 대시보드 — #136

**[확인]** 2026-11-28 프로덕션 빌드 출력에서 `/`가 동적(ƒ) 라우트로 표시된다. 서버 컴포넌트가 브라우저의 HttpOnly 세션 쿠키를
API `GET /auth/session`에 전달해 상태를 정하고, 토큰 형식이 아닌 값은 API로 보내지 않는다.
**[확인]** 2026-11-29 소유자가 실제 API(3001)와 웹(3000)을 함께 띄워 GitHub 로그인이 동작함을 확인했다(소유자 보고).
쿠키가 호스트 기준이라 포트가 달라도 전달된다는 가정([RFC 6265 §8.5](https://www.rfc-editor.org/rfc/rfc6265#section-8.5))은 이 결과로 뒷받침된다.
**[미결정]** 소유자 보고는 "로그인이 된다"까지이며, 실제 API로 한 로그아웃(204 후 쿠키 삭제)과 로그인 실패 리다이렉트 화면은 아직 직접 확인하지 않았다.

| 상태 | 화면 |
| --- | --- |
| 쿠키 없음·만료·거절(401) | GitHub 로그인 화면(현재 기능이 준비 중임을 밝힘). 로그인 버튼은 API의 `/auth/github/login` 링크 |
| 유효 | 사용자 이름과 로그아웃, "연결된 프로젝트가 없습니다. 저장소 연결은 준비 중입니다." 가짜 통계 없음 |
| API 무응답·5xx·형식 오류 | "로그인 서버에 연결할 수 없습니다"와 다시 시도. 로그아웃 상태와 구분 |

로그아웃은 서버 액션이 API `POST /auth/logout`을 `Origin: UNFOLDING_WEB_ORIGIN`으로 호출하고 결과를 셋으로 나눈다:
`ended`(204)일 때만 쿠키를 지우고, `unavailable`(그 밖의 응답·네트워크 실패)은 "잠시 뒤 다시 시도", `refused`(403, 웹·API의 `UNFOLDING_WEB_ORIGIN` 불일치 같은 설정 문제)는
"다시 시도해도 해결되지 않습니다"를 보인다. 실패하면 쿠키를 지우지 않아 브라우저는 로그아웃으로 보이는데 세션이 살아 있는 상태를 막는다.

웹 환경 변수: `UNFOLDING_API_ORIGIN`(기본 `http://127.0.0.1:3001`), `UNFOLDING_WEB_ORIGIN`(기본 `http://127.0.0.1:3000`, API의 같은 이름과 **정확히 같아야** 로그아웃이 통과한다).
**[확인]** 2026-12-15 API는 loopback(`localhost`·`127.0.0.0/8`·`[::1]`)이 아닌 `http://` `UNFOLDING_WEB_ORIGIN`을 시작 시 거부한다(`crates/app/src/config.rs` `web_origin`, #510). 쿠키가 `Secure`로 나가려면 운영 origin은 `https://`여야 한다.
**[확인]** 2026-12-21 소유자 결정(#510 이슈 코멘트): 이 거부를 확정한다. 사설 IP나 사내 스테이징도 https로 띄우며, 우회 설정은 실제로 필요해질 때까지 만들지 않는다. 세션 쿠키에 `__Host-`를 붙이는 일은 보류한다. 배포 도메인이 정해지면 하위 도메인을 다른 주체와 공유하는지 보고 별도 이슈로 다시 판단한다.
`src/shared/api/api.ts`가 서버에서만 쓰인다는 점은 주석으로만 지켜진다(`server-only` 패키지는 별도 검토 필요).

**[확인]** 2026-11-28 자동 테스트(`pnpm test:web`, Node 내장 러너, 의존성 없음, CI의 web job에서 실행) 8개:
토큰 형식, 토큰 없음·잘못된 토큰에서 API 미호출, 세션 응답 해석(이름 있음/없음/잘못된 형식), 401은 로그아웃 상태, 5xx·잘못된 본문·`user_id` 누락·네트워크 오류·타임아웃은 `unavailable`(로그아웃으로 오인하지 않음),
로그아웃 204/403/그 밖의 구분과 보내는 쿠키·`Origin` 헤더.

**[확인]** 2026-11-28 수동 확인(스크립트는 저장소에 없음, 재현하려면 가짜 API·헤드리스 Chrome 스크립트가 필요): 프로덕션 빌드를 가짜 API(요청 기록 포함)와 헤드리스 Chrome(DevTools 프로토콜)으로
6개 상태 × 1280/390px에서 보았다. 모든 상태에서 가로 넘침 없음, 버튼·링크 높이 44px, 제목이 로컬 SUIT로 렌더됨(`getPlatformFontsForNode`).
로그아웃 성공 시 쿠키 삭제와 로그인 화면, 실패(500)·거절(403) 시 쿠키 유지와 각 오류 문구를 확인했고 API가 받은 `Origin`은 웹 origin이었다.
긴 사용자 이름은 하이픈이 있는 80자 문자열로만 시험했으므로 공백·하이픈 없는 문자열의 `overflow-wrap: anywhere` 경로는 확인하지 않았다.
스크린샷 검토에서 본문 한국어가 단어 중간에서 끊기는 문제를 발견해 `word-break: keep-all`로 고쳤다.
**[미결정]** 키보드 이동·focus 표시, 색 대비 측정, 스크린 리더, 실제 API 연동 상태의 브라우저 확인은 하지 않았다.
**[확인]** 2026-11-29 #141: 로그인 실패 4종을 로그인 화면의 오류 안내로 표시한다(수동, 저장소에 없는 스크래치 스크립트로 실행한 헤드리스 Chrome 1280·390px 측정: 가로 넘침 없음, 알 수 없는 `login` 값은 무시). 키보드 이동·초점 표시는 확인하지 않았다 **[미결정]**. 운영 환경의 API 공개/내부 주소 분리는 후속 이슈에서 다룬다.

## GitHub 웹훅 수신 — #32

**[확인]** 2026-11-29 `UNFOLDING_GITHUB_WEBHOOK_SECRET`(과 `UNFOLDING_DATABASE_URL`)을 설정하면 API가 `POST /webhooks/github`를 연다. 설정하지 않으면 경로가 없다.
처리 순서: 본문 1 MiB 제한(초과 413) → `X-Hub-Signature-256` HMAC-SHA-256 상수 시간 검증(실패 401, 저장 없음) →
`X-GitHub-Delivery`·`X-GitHub-Event`·JSON 본문 검증(실패 400) → `ping`은 200만 응답 → `development_events`에 delivery ID로 기록 →
`development_event.process` 작업을 delivery ID만 담아 등록(`dedupe_key` = delivery ID) → 새 전달 202, 재전달 200. 처리를 기다리지 않고 응답한다.
저장하는 것은 이벤트 종류·설치 ID·저장소 ID·ref·수신 시각뿐이며 본문(커밋 메시지 등 코드가 섞일 수 있는 내용)은 저장·로그하지 않는다.
재전달도 작업 등록을 다시 시도하므로(중복 키로 무시됨) 기록 뒤 등록 전에 죽어도 재전달이 오면 복구된다(GitHub가 실패한 전달을 다시 보낸다는 동작은 공식 문서로 확인하지 않았다 **[추론]**).
HMAC은 새 의존성 없이 기존 `sha2`로 구현했고 RFC 4231 벡터 2개(일반 키, 블록보다 긴 키)로 검증한다. `serde_json`은 이미 쓰던 크레이트를 app의 정식 의존성으로 옮겼다.

**[확인]** 2026-11-29 통합 테스트 6개(실제 라우터·DB): 서명된 push의 메타데이터 기록과 작업 등록, 본문 미저장, 재전달(200·행 1개·작업 1개),
기록 뒤 작업이 없을 때 재전달이 복구, 틀린 비밀·본문 변조·서명 없음의 401과 저장 없음, 헤더 누락·128자 초과 ID·JSON 아님의 400, `ping`과 1 MiB 초과 본문.
수동: 실제 API 프로세스에 openssl로 계산한 서명을 보내 202·200·401과 DB 행·작업 1개를 확인했다.

**[추론]** `X-GitHub-Delivery`·`X-GitHub-Event` 헤더 이름과 1 MiB 제한이 실제 GitHub 전달에 충분한지는 공개 URL로 실제 전달을 받기 전에는 확인하지 못했다.
**[미결정]** 아직 하지 않은 것: 설치·저장소·선택 ref 검증은 설치 테이블(#31·#34)이 필요하다. 등록된 작업을 처리하는 핸들러가 없어 작업은 대기 상태로 남는다(분석 이슈에서 구현).
**[제안]** 서명만으로 서비스 사용자의 권한을 인정하지 않는다는 [보안 문서](architecture/security-and-privacy.md)의 원칙을 처리 단계에서 지킨다.

## 웹 린트 — #120

**[확인]** 2026-11-29 소유자가 ESLint를 엄격하게 쓰라고 요청했다(#120 진행 지시, 대화). 대안은 Biome이었다(의존성이 1개이고 빠를 것으로 본다 **[추론]**). 타입 인식 규칙과 Next.js 전용 규칙의 폭에서 ESLint를 택했다 **[추론]**.
`pnpm lint`가 `apps/web`을 검사하고 CI web job의 Lint 단계가 `--max-warnings 0`으로 실행한다.
규칙: `eslint-config-next`(core-web-vitals: react·react-hooks·jsx-a11y·next) + typescript-eslint `strictTypeChecked`·`stylisticTypeChecked`
+ `eqeqeq`·`curly`·`no-console`·`consistent-type-imports`·`no-unnecessary-condition` 등. 의도적 위반 파일로 7건이 모두 잡힘을 확인했다(수동).
**[확인]** 2026-11-29 `pnpm lint`는 기존 코드를 고친 뒤 오류·경고 0건으로 통과했다(TypeScript 6.0.3이 TypeScript 7.0.2용 `tsconfig.json`을 읽는 조합 포함). `pnpm test:web` 8건·`pnpm typecheck`·`pnpm build:web`도 통과했다.
기존 코드의 지적(테스트의 `Array<T>`·`type`→`interface`·`String(Request)`, 로고의 `<a href="/">`→`next/link`, `postcss.config.mjs`의 익명 default export)은 이 변경에서 고쳤다.
"다시 시도" 링크는 일부러 일반 `<a>`로 두고 해당 줄만 규칙을 끈다. 전체 새로고침이어야 세션을 API에서 다시 읽는다(클라이언트 이동이 라우터 캐시를 재사용하는지는 확인하지 않았다 **[추론]**).

**[확인]** 2026-11-29 도구는 `tools/lint` 워크스페이스 패키지에 격리했다. 이유(모두 로컬 확인):
웹 앱의 `typescript` 7.0.2는 JS API가 없어(`require('typescript').createSourceFile`이 `undefined`) typescript-eslint가 동작하지 않고,
typescript-eslint 8.74.0의 peer 범위는 `typescript <6.1.0`이다. 그래서 린트 패키지만 `typescript` 6.0.3을 쓰고 앱의 `tsc`는 7.0.2를 유지한다.
ESLint는 9.39.5다. 10.16.0은 `eslint-plugin-import`·`jsx-a11y`·`react`의 peer 범위(`^9`까지) 밖이다. pnpm이 9.39.5에 deprecated 표시를 보여 주므로 플러그인이 10을 지원하면 올린다 **[추론]**(deprecated 사유는 확인하지 않았다).
라이선스는 eslint·typescript-eslint·eslint-config-next MIT, typescript 6.0.3 Apache-2.0이다. 잠금 파일이 크게 늘지만(생성 파일) 개발 의존성이라 배포 번들에 들어가지 않는 것으로 본다 **[추론]**.
**[미결정]** 앱이 TypeScript 7.1 이상의 JS API를 쓰게 되면 `tools/lint`의 별도 `typescript`는 없앨 수 있다.

## 커밋 훅(husky) — #167

**[확인]** 2026-11-29 husky 9.1.7(MIT)로 `.husky/pre-commit`을 두었다. 스테이징된 파일이 웹(`apps/web/`·`tools/lint/`·`package.json`·`pnpm-lock.yaml`)이면 `pnpm lint`,
Rust(`*.rs`·`Cargo.toml`·`Cargo.lock`)면 `cargo fmt --all --check`를 실행하고 실패하면 커밋을 막는다. CI(`app` 워크플로)가 최종 경계이며 CI에서는 `HUSKY=0`이다.
도구(`pnpm`·`cargo`)가 PATH에 없거나 Node 버전이 `.nvmrc`와 다르면(예: nvm이 적용되지 않은 셸) 경고만 하고 린트를 건너뛴다(fail open, CI가 보완).
**[확인]** 2026-11-29 Node 20 셸에서 `pnpm`이 engine 오류로 커밋을 막는 것을 겪었고, 위 버전 확인을 추가한 뒤 경고 후 통과함을 확인했다. `--no-verify` 금지 규칙은 그대로다([AGENTS.md](../AGENTS.md)).
**[확인]** 2026-11-29 시험(수동): 웹 린트 위반(`==`)이 스테이징되면 커밋 차단, 포맷이 틀린 Rust 파일이 스테이징되면 커밋 차단, 정상 변경은 통과(Node 26에서 위반 차단, Node 20에서는 경고 후 통과).
시험 중 크레이트에 연결되지 않은 새 `.rs` 파일은 rustfmt가 검사하지 않아 통과하는 것을 확인했다(모듈로 선언된 파일만 검사된다).
**활성화:** 새로 `pnpm install`이 설치 작업을 할 때 `prepare`가 실행되어 `core.hooksPath`가 `.husky/_`로 설정된다.
이미 설치가 끝난 체크아웃에서는 `pnpm install`이 아무것도 하지 않아 `prepare`가 돌지 않으므로(확인함) 한 번 `pnpm prepare`를 실행한다. 로컬 git 설정이 바뀐다는 점을 알아 둔다.
GUI 도구(VS Code의 커밋 버튼 등)에서 `pnpm`·`cargo`를 못 찾으면 경고 후 통과한다. 필요하면 husky 9의 `~/.config/husky/init.sh`에서 nvm·cargo 경로를 불러온다 **[추론]**(이 방법은 시험하지 않았다).

## 접근성 자동 검사 — #27

**[확인]** 2026-11-29 `pnpm build:web` 뒤 `pnpm a11y`가 axe-core(`@axe-core/playwright`)를 설치된 Chrome에서 실행한다(브라우저 내려받기 없음, `CHROME_PATH`로 경로 지정 가능).
화면 상태 10종(로그인, 로그인 실패 4종, 대시보드, 긴 이름, 로그아웃 실패·거부, API 장애)을 라이트·다크 × 1280·390px로 40회 검사하며,
규칙 태그는 wcag2a·2aa·21a·21aa·22aa와 best-practice다. 가짜 API가 상태를 만든다. 위반이 하나라도 있으면 실패한다. CI web job의 Accessibility 단계가 같은 명령을 돈다.
키보드 검사 포함: Tab이 조작 요소에 닿고 초점을 받은 모든 요소에 윤곽선이 보여야 한다.
**[확인]** 2026-11-29 현재 40회 모두 위반 0건. 검사가 실제로 잡는지 시험했다(수동): 라이트 보조색을 `#c0c8d0`으로 바꾸면 color-contrast 18건, 포커스 윤곽선을 끄면 80건이 나왔고 원복했다.
새 개발 의존성(웹): `@axe-core/playwright` 4.14.1·`axe-core`(MPL-2.0, 파일 단위 카피레프트라 개발 도구로 쓰며 수정·배포하지 않는다), `playwright-core` 1.65.1(Apache-2.0).
대안: jsdom 기반 검사(색 대비를 계산하지 못함), 브라우저 번들을 내려받는 Playwright 전체(수백 MB). 설치된 Chrome만 쓰는 이유다.
**[확인]** 2026-11-29 GitHub 호스트 러너(ubuntu-latest)에서 같은 명령이 Chrome을 찾아 40회 검사·위반 0건으로 통과했다(PR #169의 CI 로그).
**[미결정]** 자동 검사는 WCAG의 일부만 잡는다. 스크린 리더로 읽기·줌 확대·실제 OS 설정 전환은 사람이 확인해야 하며 아직 하지 않았다.

## 웹 CSP nonce — #583

**[확인]** 2026-12-21 웹은 `apps/web/proxy.ts`에서 요청마다 nonce를 만들어 `Content-Security-Policy`를 강제한다(정책 값은 `apps/web/src/_app/security-headers.ts`). Next.js가 nonce를 자기 스크립트에 붙이므로 스크립트에 할 일은 없다. 인라인 `<script>`나 외부 스크립트를 새로 넣으면 막힌다. 꼭 필요하면 `headers()`의 `Content-Security-Policy`에서 nonce를 읽어 `nonce` 속성으로 넘긴다. `next dev`는 React가 `eval`을 쓰므로 `'unsafe-eval'`을 더한다. 모든 페이지는 루트 레이아웃의 `dynamic = "force-dynamic"`으로 요청마다 렌더링한다(정적 페이지에는 nonce를 넣을 수 없다). 근거와 렌더링 영향은 [위협 모델 점검](security/threat-model-review-2026-12.md) #29 참고.

## 계정 삭제 — #256

**[확인]** 2026-12-01 `DELETE /account`(Origin·세션 쿠키 규칙은 로그아웃·동의와 같고 사용자는 쿠키로만 정한다)가 삭제를 시작한다.
상태: 활성 → **차단(blocked)**(`users.deletion_started_at`, 세션 검증이 즉시 거부해 모든 인증 라우트가 401) → **완료(deleted)**(사용자 행 삭제 + `deleted_accounts` 묘비).
순서: 차단·세션 폐기 → 동의 철회 → 자격 증명 삭제 → 사용자 job 취소(fence 증가, 낡은 워커의 heartbeat·complete는 실패) → 한 트랜잭션으로 job 삭제·사용자 삭제(FK cascade)·묘비 기록.
모든 단계는 멱등이며 워커 루프가 `account_deletion::sweep`으로 미완료 삭제를 이어서 끝낸다. 요청 중 실패하면 202 `{"state":"blocked"}`를 돌려주고 쿠키는 이미 무효다.

**[확인]** 2026-12-09 #412 worker는 만료·폐기된 세션과 만료·소진된 GitHub 연결 state를 `UNFOLDING_PURGE_INTERVAL_SECS`(기본 3600초)마다 지운다. 동작·로그 규칙은 [contracts/github-projects.md](../contracts/github-projects.md#282-part-a-설치-시작과-setup-callback)가 정본이다.

**[확인]** 2026-12-01 워커 루프는 같은 반복(유휴 폴링 간격, 기본 2초마다)에 `document_store::sweep_expired`도 실행해, 보관 기간(`UNFOLDING_DOCUMENT_RETENTION_DAYS`, 기본 14일, 업로드 시 `expires_at`로 기록)이 지난 문서를 삭제한다. 업로드가 꺼져 있어도 항상 실행하며(남은 문서가 만료되도록, 무해) 멱등이다. 실패는 안정 코드 `document_sweep_failed`만 로그에 남기고 워커는 계속 돈다.
묘비는 불투명 id와 `deleted_at`만 갖는다. 트리거가 같은 id의 사용자 재생성과 그 계정 소유 job의 새 등록을 막는다. `jobs.owner_id`는 FK 없이 둔 소유자 열이다.
**[제안]** `ai_usage` 행은 계정 예산 사용액이므로 계정·프로젝트를 지워도 바로 삭제하지 않는다. **[확인]** 2026-12-22 #593: worker 주기 정리(`purge::USAGE_RETENTION`, [`purge.rs`](../crates/app/src/purge.rs))가 시작한 지 180일이 지난 행을 지운다(#101 잠정값, 법률 검토 전). 만료된 예약은 같은 lane의 다음 호출이 있어야 정산되므로, 버려진 예약도 만료가 지났으면 함께 지운다. #69에서 추가한 `user_id`·`project_id`는 FK `ON DELETE SET NULL`이라 사용자 행 삭제(프로젝트는 cascade로 함께 삭제)가 두 열을 비운다. 남는 것은 불투명 계정 id 문자열과 모델·토큰·비용 수치이며, 연결고리는 묘비의 같은 id뿐이다.
**[확인]** 2026-12-17 #67 프로젝트 삭제 완료(`project_deletion::sweep`, 워커 루프가 실행): `deleting` 프로젝트의 job·스냅샷(결과·후보·경로는 cascade)·진척·검토 override·파일 요약·프로젝트 코드 전송 동의 행을 한 트랜잭션에서 지우고, 잔존 행 점검이 0일 때만 `deleted` 묘비로 바꾼다(남으면 롤백해 `deleting`으로 두고 다음 sweep이 재시도). 묘비 행은 남으므로 FK cascade가 일어나지 않아 명시적으로 지운다. 출처: 로컬 PostgreSQL 16 `cargo test -p unfolding-adapters --test project_deletion` 3개 통과. **[미결정]** `deleting`으로 보내는 API는 #559다.
**[확인]** 2026-12-26 #587 삭제 예외: `ai_provider_deletion_requests`(AI 공급자 삭제 요청 기록)는 프로젝트 삭제가 지우지 않고 `residual_rows`에도 넣지 않는다. 프로젝트 열이 없고, 이 프로젝트의 코드를 공급자에게 지워 달라고 요청했다는 기록 자체이기 때문이다. 계정 삭제는 `user_id`만 비우고 행을 남긴다. 프로젝트 삭제 요청·계정 삭제(동의 철회 단계와 사용자 행 삭제 직전)가 같은 트랜잭션에서 이 항목을 만들거나 넓힌다. 규칙과 한계는 [AI 공급자 삭제 요청 기록](security/developer-data-privacy.md#ai-공급자-삭제-요청-기록-587)에 있다. 출처: 로컬 PostgreSQL 16 `cargo test -p unfolding-adapters --test ai_provider_deletion`.
**[확인]** 2026-12-01 소유자가 사용량·감사 행의 보관 기간을 법률 검토 이후로 보류했고, 2026-12-15 #101에서 180일 잠정값을 정했다. 사용량 삭제는 위 #593으로 구현했다. **[미결정]** 180일의 법률 검토 결과. 백업 복원, 제공자 측 삭제, 저장소·스냅샷·레슨 데이터, UI는 이 슬라이스 밖이다.

## AI 사용액 운영자 보기 — #461

**[확인]** 2026-12-10 #461 결정 A(이슈 코멘트): `UNFOLDING_OPERATOR_GITHUB_IDS`(쉼표로 구분한 GitHub 숫자 사용자 id, 기본 비어 있음)에 든 계정만 `GET /ai/spend?from=YYYY-MM-DD&to=YYYY-MM-DD`를 읽는다. 비어 있으면 라우트를 붙이지 않고, 로그인하지 않았거나 목록에 없는 사용자도 404를 받는다. 출처: `crates/app/src/spend.rs`, `crates/app/tests/spend.rs`.

- 응답 `groups`는 정산된 `ai_usage` 행을 KST 정산일 × 사용자 × 프로젝트 × 서비스로 합친 micro-credit(`micro_credits`)과 호출 수(`calls`)다. usage를 모르는 호출은 예산과 같이 예약액으로 센다. 아직 `reserved`인 호출은 넣지 않는다.
- 사용자나 프로젝트를 모르는 시스템 호출은 `user_id`·`project_id`가 `null`인 별도 묶음이다.
- **[제안]** 공급자 계정(`account`)은 묶음 기준이 아니어서 계정이 달라도 합쳐진다. 계정별 보기가 필요하면 후속 이슈로 추가한다.
- 범위는 최대 366일이다. 다만 `ai_usage`는 180일 뒤 지워지므로(#593) 그보다 오래된 구간은 비어 보인다. 응답에 프롬프트·저장소 내용은 없고, 로그에 사용자 id를 남기지 않는다.
- **[확인]** 2026-12-25 #589: 응답하기 전에 운영자의 GitHub id, 시각, 접속 주소, 응답에 든 사용자 id를 `operator_access_records`에 남긴다. 기록하지 못하거나 접속 주소를 모르면 500이다. 거절한 요청(404, 400)은 남기지 않는다. 이 기록은 `ai_usage`와 함께 지워지지 않는다([보관 기간](security/developer-data-privacy.md#기록-종류별-보관-기간-589)).

## 요청 한도 — #509

**[확인]** 2026-12-15 #509 1단계: 아래 라우트는 프로세스 안 토큰 버킷으로 요청 수를 제한한다. 버킷이 비면 공통 오류 형식의 `429 rate_limited`(`retryable: true`)와 `Retry-After`(RFC 9110 §10.2.3의 delay-seconds 형식, 토큰 하나가 돌아올 때까지를 초 단위로 올림)로 답한다. 응답과 로그에는 요청 내용·IP·사용자 id·토큰이 없다(출처: `crates/app/src/rate_limit.rs`, `crates/app/src/error.rs`, `crates/app/tests/rate_limit.rs`의 60초·59초 뒤 `Retry-After` 검사). 새 의존성은 없다.

| 설정(`<burst>/<초>`, 각 1~86400) | 기본 | 대상과 키 |
| --- | --- | --- |
| `UNFOLDING_RATE_LIMIT_AUTH` | `20/60` | `GET /auth/github/login`·`/callback`, 클라이언트 IP별(두 라우트가 버킷 공유, burst 2 이상만 허용). 거절된 callback은 처리하지 않으므로 state 쿠키를 지우지 않는다 |
| `UNFOLDING_RATE_LIMIT_GITHUB` | `30/60` | `POST /projects`·저장소 목록·`POST /projects/{project_id}/analysis`, 사용자별(버킷 공유, GitHub 쿼터 보호) |
| `UNFOLDING_RATE_LIMIT_DOCUMENTS` | `10/60` | `POST /documents`·`POST /documents/{id}/preview`, 사용자별(버킷 공유) |
| `UNFOLDING_RATE_LIMIT_WEBHOOK_FAILURES` | `10/60` | `POST /webhooks/github` 서명 실패, 클라이언트 IP별. 한도를 넘은 실패는 401 대신 429다. HMAC은 항상 검사하므로 같은 주소의 위조 요청이 정상 전달을 막지 못한다 |

- 사용자별 한도는 세션 확인 뒤, 입력 검사와 GitHub·저장소 호출 전에 토큰을 쓴다. 잘못된 요청도 토큰을 쓴다.
- 클라이언트 IP는 TCP 상대 주소이고 `X-Forwarded-For`는 믿지 않는다. IPv6는 /64 단위로 묶는다.
- 추적하는 키는 최대 10만 개다. 이 수에 이르면 새 키가 가득 찬 버킷을 지운다(초당 최대 1회). 지울 것이 없으면 새 키는 버킷 하나를 함께 쓴다. 이미 추적 중인 키의 버킷은 유지되고, 한도는 닫힌 쪽으로 실패한다.
- **[확인]** 2026-12-21 소유자 결정(#509 이슈 코멘트): 기본 수치는 위 표대로 확정하고, 온보딩 뒤 429 비율을 보고 조정한다. 추적 키 상한을 넘을 때 닫힌 쪽으로 실패하는 지금 방식을 유지한다.
- **[확인]** 2026-12-21 API는 단일 replica로 운영한다. 버킷은 프로세스 메모리에 있어 재시작하면 초기화되며, 지금 단계에서는 이를 받아들인다. replica를 늘릴 때 공유 저장소 이슈를 열고 Postgres를 먼저 검토한다.
- **배포 체크리스트(#509):** 클라이언트 IP는 TCP 상대 주소만 쓴다. 리버스 프록시나 로드밸런서 뒤에 배포하기로 하면, 배포 **전에** 후속 이슈를 처리한다. 그 이슈는 신뢰할 프록시 주소 목록을 설정으로 받고, 그 주소에서 온 요청만 `X-Forwarded-For`의 마지막 비신뢰 홉을 쓰게 한다. 이 처리 없이 프록시 뒤에 두면 모든 요청이 프록시 IP 하나로 묶여 전체 사용자가 로그인 한도를 함께 쓴다.

**[확인]** 2026-12-15 #509 2단계: 저장 상한과 동시 미리보기 상한을 추가했다. 아래 표의 동작과 목록은 이 줄의 출처로 확인했다(출처: `crates/adapters/src/document_store.rs`의 `store`, `crates/app/src/preview.rs`, `crates/adapters/tests/documents.rs`, `crates/app/tests/document.rs`, `crates/app/tests/preview.rs`).

**[확인]** 2026-12-21 기본값(#509 소유자 답변으로 확정):

| 설정 | 기본 | 동작 |
| --- | --- | --- |
| `UNFOLDING_DOCUMENT_QUOTA_COUNT` | `20` (1~10000) | 사용자별 만료되지 않은 문서 수 |
| `UNFOLDING_DOCUMENT_QUOTA_BYTES` | `209715200` (200 MiB, `UNFOLDING_DOCUMENT_MAX_BYTES` 이상) | 사용자별 만료되지 않은 문서의 총 바이트 |
| `UNFOLDING_PREVIEW_MAX_CONCURRENT` | `2` (1~64) | 프로세스 전체에서 동시에 도는 미리보기 파싱 수 |

- 새 문서가 상한을 넘으면 아무것도 저장하지 않고 `429 quota_exceeded`(`retryable: false`)와 `Retry-After`(가장 오래된 문서가 만료될 때까지의 초)로 답한다. 검사는 사용자 잠금을 잡은 트랜잭션 안에서 하므로 동시 업로드가 상한을 넘지 못한다. 같은 바이트의 재업로드는 새 문서가 아니라 기존 행을 돌려준다.
- 미리보기 슬롯이 모두 차 있으면 기다리지 않고 `429 rate_limited`와 `Retry-After: 1`로 답한다. 슬롯은 문서를 열기 전에 잡는다. 슬롯은 blocking 파싱 작업(텍스트·OCR)이 쥐고 있어서, 클라이언트가 연결을 끊거나 파싱 시간 제한으로 응답이 먼저 나가도 그 작업이 끝나야 슬롯이 돌아온다.
- **[추론]** 동시 미리보기 상한도 프로세스별이라 replica가 N개면 N배다. 지금은 단일 replica로 운영한다.

### AI 플랫폼 체험 계정 한도 (#40, #69)

**[확인]** 2026-12-19 #69: 설정은 `crates/app/src/config.rs`의 `ai_platform_limits`가 읽어 `Config.ai_platform_limits`(`budget::Limits`)로 만든다. AI를 부르는 job(#500 PR B)이 플랫폼 체험 계정 호출에 이 값을 넘긴다. 아직 이 값을 쓰는 호출부는 없다. 단위는 micro-credit(1크레딧 = 1,000,000)이다.

**[제안]** 기본값(#40 수치 결정 전까지의 제안값):

| 설정 | 기본 | 동작 |
| --- | --- | --- |
| `UNFOLDING_AI_DAILY_MICRO_CREDITS` | `10000000000` (1만 크레딧, 1 이상) | 계정×서비스 하루 예산. 공급자 공개 llm 기본값과 같다 |
| `UNFOLDING_AI_CONCURRENT_CALLS` | `1` (1~64) | 계정×서비스 동시 호출 수. 공급자 공개 기본값과 같다 |
| `UNFOLDING_AI_MARGIN_PERCENT` | `20` (0~1000) | 예약액 여유율 |
| `UNFOLDING_AI_USER_DAILY_MICRO_CREDITS` | `2000000000` (2천 크레딧, 1 이상) | 사용자 한 명의 하루 상한. 용량 시나리오의 초기 분석+레슨 20개(1,700크레딧)가 들어간다 |

- 사용자별 상한을 끄는 값은 없다. 사용자 위임 계정은 이 설정을 쓰지 않고 `user_daily_micro_credits: None`을 넘긴다.
- 범위 밖·숫자가 아닌 값은 설정 이름만 담은 오류로 시작을 거부한다.
- **[미결정]** 수치는 #40에서 정한다.

### 최초 분석의 AI 공급자 설정 (#609)

**[확인]** 2026-12-24 [`analysis_ai_settings`](../crates/app/src/analysis_ai_settings.rs)가 `analysis_initial`의 AI 단계 설정을 읽고 검증한다. 아직 worker에 등록하지 않아 지금은 이 값을 읽는 프로세스가 없다.

| 설정 | 값 |
| --- | --- |
| `UNFOLDING_JEB_TOKEN` | JEB 자격 증명(비밀 값). 오류와 `Debug`에 나오지 않는다 |
| `UNFOLDING_JEB_MODEL` | 모델 이름. 요약·기능 매핑·기술 분석이 같은 모델을 쓴다 |
| `UNFOLDING_JEB_INPUT_CREDITS` | 새 입력 100만 토큰당 크레딧(1~1000000 정수, 아래 두 설정도 같다) |
| `UNFOLDING_JEB_CACHED_INPUT_CREDITS` | 캐시된 입력 100만 토큰당 크레딧 |
| `UNFOLDING_JEB_OUTPUT_CREDITS` | 출력 100만 토큰당 크레딧 |

- 다섯 개를 모두 설정하거나 모두 비운다. 일부만 있거나 값이 잘못되면 설정 이름만 담은 오류가 난다. 가격이 틀리면 예산 계산이 어긋나므로 기본값이 없다.
- **[확인]** 2026-12-24 [JEB 공개 서비스 목록](https://jeb.https.gsmsv.site/api/services)의 `flash-next` 가격은 토큰당 새 입력 0.001, 캐시된 입력 0.0001, 출력 0.03크레딧이다. 위 설정으로는 `1000`, `100`, `30000`이다.
- 모두 설정해도 `UNFOLDING_EXTERNAL_AI_TRANSFER_ENABLED`가 꺼져 있으면 공급자를 만들지 않는다.
- **[제안]** 단계별 한도는 골든셋 평가(`crates/adapters/tests/golden_feature_map.rs`)에 쓴 값을 코드에 고정했다. 출력은 요약 4,000·매핑과 기술 분석 8,000토큰, 호출당 180초, 요약 묶음은 50,000바이트·20개·최대 50묶음, 매핑과 기술 분석 입력은 100,000바이트다. 운영에서 바꿀 근거가 생기면 설정으로 뺀다.
- 원장의 계정과 서비스 이름은 `jeb-platform`과 `llm`으로 고정이다. 공급자가 키가 아니라 계정과 서비스 단위로 한도를 세므로([JEB 문서 확인 기록, 2026-11-28](architecture/ai-architecture.md)), 토큰을 바꿔도 서비스가 기록하는 하루 예산이 새로 시작되지 않는다.

## 문서 파싱 job — #291

**[확인]** 2026-12-01 저장된 문서를 백그라운드로 파싱하고 결과를 저장한다(AI 호출·마스킹·OCR·UI 없음).
- **설정(기본값 없음, 소유자 결정 #178)**: `UNFOLDING_PARSE_MAX_PAGES`, `UNFOLDING_PARSE_MAX_DECOMPRESSED_BYTES`, `UNFOLDING_PARSE_TIMEOUT_MS`, `UNFOLDING_PARSE_MAX_OBJECTS`, `UNFOLDING_PARSE_COVERAGE_THRESHOLD`(쪽당 최소 비공백 글자, `min_page_chars`). 마스킹 미리보기(#292)와 같은 한 세트를 `preview::PreviewConfig::from_lookup` 한 곳에서 읽는다. 전부 양의 정수여야 하고 하나도 없으면 기능이 꺼진다(라우트 미마운트, 워커가 핸들러 미등록). 일부만 있거나 값이 잘못되면 값을 출력하지 않고 변수 이름만 밝히며 기동을 거부한다.
- **로컬 OCR(#470, 선택)**: `UNFOLDING_OCR_TESSERACT`(`tesseract` 실행 파일)를 설정하면 parse job과 마스킹 미리보기가 이미지 쪽을 읽는다. `UNFOLDING_OCR_TESSDATA`는 `kor`·`eng` 데이터 폴더다. 설치·언어 데이터와 한계는 [Document Ingestion](architecture/document-ingestion.md)의 "로컬 OCR 구현"이다.
- **job**: 종류 `parse_document`, `owner_id` 설정(계정 삭제가 취소·삭제), 중복 키 = 사용자·문서 id·sha256·파서 버전·한도 버전, payload는 `user_id`·`document_id`만 담는다. 핸들러는 시작할 때 저장·분석 동의를 Gate로 확인하고, 복호화·파싱 뒤 게시 직전에 같은 사용자 행 잠금 트랜잭션에서 동의·job fence(취소 요청 포함)·문서 존재를 다시 확인한다. 하나라도 어긋나면 아무것도 쓰지 않는다(동의 철회는 `consent_withdrawn`으로 재시도 없이 실패, 낡은 fence는 조용히 종료). 파서의 거부(`rejected_*`, `unsupported_scanned`, `parse_failed`)는 job 실패가 아니라 문서의 파싱 상태로 저장한다.
- **저장**: 테이블 `document_parses`(마이그레이션 `20261201153000`). 문서당 한 행(재파싱은 교체), FK `document_versions`·`users` 모두 `ON DELETE CASCADE`. 열은 상태·파서 버전·쪽 수·쪽별 글자 수(`coverage_pages`/`coverage_chars`)·누락 쪽·경고 코드·한도 종류와, 암호화된 쪽 텍스트(`key_id`·`wrapped_key`·`ciphertext`, 컨텍스트 = 사용자 id + 문서 id)다. 평문 텍스트 열은 없다. 문서 만료·저장 동의 철회·계정 삭제는 cascade로, 분석 동의 철회는 `consent_store`의 훅이 같은 트랜잭션에서 파싱 행과 끝난 `parse_document` job을 삭제하고 진행 중 job에 취소를 요청한다(이후 다시 동의하면 새로 파싱할 수 있다).
- **엔드포인트**: `POST /documents/{id}/parse`(세션 쿠키·Origin 검사, 사용자는 쿠키로만 정함) → `202 {"state":"accepted"}`, 저장·분석 동의가 없으면 `403 consent_required`, 다른 사용자의 문서나 잘못된 id는 `404`. 업로드 라우트와 같은 조건에 위 설정이 모두 있을 때만 마운트한다. `GET /documents/{id}`는 `parse`(상태·쪽 수·쪽별 글자 수·누락 쪽·경고 코드·한도·시각, 없으면 `null`)를 함께 돌려주며 텍스트는 절대 포함하지 않는다.
- **로그**: 로그에는 job id·종류·안정 코드만 남고 문서 텍스트·해시·사용자 id는 남지 않는다. 복호화된 쪽(`StoredPage`)의 `Debug`는 텍스트를 가린다.

## 패닉 로그에 입력 조각 남기지 않기 — #290

**[확인]** 2026-12-01 `unfolding-app`은 시작 시(tracing 초기화 직후, API·워커 공통) 프로세스 전역 패닉 훅(`crates/app/src/panic_hook.rs`)을 설치한다. 훅은 안정 코드 `panic_caught`, 스레드 이름, `file`·`line`만 JSON 로그(`error`)로 남기고 패닉 메시지·페이로드는 읽지도 출력하지도 않는다. 기본 훅을 대체하므로 백트레이스도 출력하지 않는다: `RUST_BACKTRACE=1`로 테스트를 돌려 stderr에 아무것도 나오지 않음을 확인했다.
PDF 파서의 `catch_unwind`는 페이로드를 `_`로 버리고 안정 실패 `ParserFailed`만 돌려준다(포맷·downcast 없음). 테스트: `crates/app/tests/panic_hook.rs`(`&str`·`String` 페이로드의 sentinel이 로그에 없고 코드·위치는 있음), `pdf_parser`의 `string_payload_panic_leaves_no_sentinel`.
**[확인]** 한계: 훅은 `unfolding-app` 프로세스에만 적용된다. 이 설치 전(설정 로드 실패 등)의 패닉은 기본 훅이 메시지를 stderr에 쓴다. 로그 수준이 `error`를 막으면(`off`) 위치도 남지 않는다. 라이브러리 테스트 바이너리는 기본 훅을 쓴다. `panic=abort/unwind` 설정은 바꾸지 않았다.

## 문서 처리 오류·로그에 문서 내용 남기지 않기 — #303

> **[확인]** 2026-12-02 감사 기준. 업로드·파싱 job·미리보기·동의·계정 삭제 경로에서 오류 `Display`/`Debug`, 로그·tracing 필드, HTTP 오류 본문에 문서 내용(본문, 메타데이터, 이름, 식별자, 마스킹 값)이 나오지 않는다. 감사 결과 목록은 PR 본문에 있다.

- **보장**: `LopdfParser`는 lopdf 오류를 `ParseFailure`의 안정 코드(`rejected_corrupt` 등)로만 바꾸고 오류 문자열은 읽지 않는다(lopdf 0.47 `Error`는 `Syntax`·`DictKey`·`InvalidStream` 등에서 입력 조각을 담을 수 있다). 앱 핸들러는 저장소·파서 오류를 `|_|`로 버리고 `ErrorKind`나 job 코드만 낸다. HTTP 로깅 계층은 메서드, 매칭된 라우트 패턴, 상태, 시간만 남기며 URI·쿼리·헤더·본문은 남기지 않는다.
- **검증**: `crates/adapters/tests/pdf_error_output.rs`(객체 문자열·이름·필터·메타데이터·스트림·깨진 xref·암호화 핸들러에 sentinel을 넣은 PDF 22개의 결과 `Display`/`Debug`, lopdf가 입력을 담을 수 있음을 보이는 canary), `crates/app/tests/error_output.rs`(PostgreSQL 필요: 미리보기·파싱 엔드포인트·업로드·문서 조회의 응답 본문, 파싱 job과 워커의 tracing 전체 출력, `jobs.last_error`).
- **한계**: 성공한 미리보기 응답은 의도적으로 마스킹된 본문을 담는다. sentinel 테스트는 본문 텍스트가 아닌 위치에만 sentinel을 둔다. lopdf가 내부에서 쓰는 `log` 출력은 구독자가 없어 버려진다(`tracing-log` 미사용)는 점은 코드 검토로 확인했고 테스트로 고정하지 않았다.

## 문서 마스킹 미리보기 — #292

> **[확인]** 2026-12-01 구현 기준. `POST /documents/{id}/preview`(JSON 본문 `{"identifiers":["<이름>","<주소>"]}`)는 로그인한 소유자의 저장 문서를 복호화해 기존 parser(#276)로 파싱하고 `minimal_text` 후 `mask`를 적용한 결과를 돌려준다. 외부 전송 동의를 읽거나 암시하지 않으며 어떤 provider에도 아무것도 보내지 않는다.

- **계약**: 응답 `state`(`parsed`/`partial`, 실패는 `unsupported_scanned`·`rejected_encrypted`·`rejected_limit`(+`limit`)·`rejected_corrupt`·`parse_failed`이며 실패에는 본문 없음), `text`(마스킹된 최소 텍스트), `counts_by_kind`, `warnings`(kind와 범위만, 범위는 마스킹 전 최소 텍스트의 문자 오프셋), `confidence`, `missing_pages`. 항상 `Cache-Control: no-store`.
- **인증/동의**: 세션 쿠키 사용자만. 다른 사용자 문서·없는 id는 `404`. 저장과 분석 동의가 모두 있어야 하며 아니면 `403 consent_required`.
- **본인 식별자**: 본문 `identifiers`(이름, 주소; 최대 8개, 각 200자 이하, 알 수 없는 필드 거부 `400`)는 요청에서만 쓰고 URL·로그·저장소에 남기지 않는다. 쓰기 라우트처럼 `Origin`이 웹 origin과 같아야 한다(아니면 `403`).
- **설정(기본값 없음)**: `UNFOLDING_PARSE_MAX_PAGES`, `UNFOLDING_PARSE_MAX_DECOMPRESSED_BYTES`, `UNFOLDING_PARSE_TIMEOUT_MS`, `UNFOLDING_PARSE_MAX_OBJECTS`, `UNFOLDING_PARSE_COVERAGE_THRESHOLD`(쪽당 최소 비공백 문자 수). 하나도 없으면 라우트를 마운트하지 않고(`404`), 일부만 있으면 시작을 거부한다. 문서 업로드 라우트가 켜진 경우에만 마운트된다. 출력 크기는 이 상한이 제한한다.
- **하지 않는 것**: AI 호출, 파싱·마스킹 텍스트의 저장·캐시·로그, UI, 전송기. 마스킹은 완전 제거를 보장하지 않는다(잔여 위험 경고는 휴리스틱).

## 커밋 소스 수집 HTTP 경계 검증 — #317

**[확인]** 2026-12-03 [경계 테스트](../crates/adapters/tests/commit_source_http.rs) 6개와 [기존 GitHub HTTP 테스트](../crates/adapters/tests/github_local_server.rs) 5개를 로컬에서 통과했다. 실행: `cargo test -p unfolding-adapters --test commit_source_http --test github_local_server --locked`. 루프백 서버·합성 토큰·합성 tar.gz만 사용하며 DB나 실제 GitHub는 필요 없다.

**[확인]** 새 검증 범위는 고정 SHA 요청의 교차 호스트 리다이렉트 시 Authorization 제거, chunked/연결 종료형 응답의 다운로드 상한과 정확한 상한 허용, 본문 없는 과대 Content-Length의 조기 거절, 끊긴 본문·호출자 설정의 헤더/본문 timeout에 대한 고정 실패 값이다. 상위 응답의 표식이나 합성 토큰이 반환 오류에 섞이지 않는지도 확인한다. HTTP 수집 성공 후 workspace 해제, 일부 파일을 쓴 뒤 크기 초과, 잘못된 gzip, 다운로드 초과·공급자 거절 후 잔여 폴더가 없음을 확인한다. 기본 요청·상태 코드 매핑은 기존 테스트가 담당한다.

**[확인]** 이 결과는 합성 전송·라이브러리 수명 범위의 검증이다. #33의 실제 설치 권한·토큰 발급/워커 연결, 운영 시간·용량 한도 승인, 취소·crash 잔여물 sweeper와 실제 저장소 검증은 포함하지 않는다. #33은 열어 두고 #99/#101의 실제 데이터 게이트를 유지한다.
