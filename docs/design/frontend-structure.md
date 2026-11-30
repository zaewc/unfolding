# Frontend Structure — Next.js 앱의 FSD 구성 규칙

> **[확인]** 2026-11-30 소유자 요청 [#229](https://github.com/zaewc/unfolding/issues/229): Next.js 앱은 FSD(Feature-Sliced Design)로 구성한다.
> **[제안]** 아래는 팀이 따르는 구조 규칙이다.
> **[확인]** 2026-11-30 [#233](https://github.com/zaewc/unfolding/issues/233): 경계 검사는 ESLint 코어 `no-restricted-imports`(새 의존성 없음)로 `pnpm lint`에서 강제한다. 하단 "경계 검사 도구".
> **[확인]** 2026-11-30 [#232](https://github.com/zaewc/unfolding/issues/232): FSD 레이어와 Next.js 폴더의 배치를 아래 "Next.js와의 배치"로 확정했다. 근거는 FSD·Next.js 공식 문서이며 출처와 확인일을 본문에 적었다.
> **[미결정]** `proxy.ts` 위치(현재 파일 없음).
> **[확인]** 2026-11-30 [#234](https://github.com/zaewc/unfolding/issues/234): `apps/web`을 이 구조로 이전했고 별칭 해석과 `_app` 배치 결정을 아래에 기록했다.

## 규칙

**[확인]** 새 Next.js 앱과 새 프런트엔드 작업은 FSD 레이어로 나눈다.

| 레이어 | 책임 — **[제안]** |
| --- | --- |
| app | 앱 초기화, 전역 provider·스타일·라우팅 연결 |
| pages | 화면 단위 조합. 비즈니스 로직을 직접 갖지 않음 |
| widgets | 여러 feature·entity를 묶은 독립 UI 블록 |
| features | 사용자 행동 단위(예: 저장소 연결 확인) |
| entities | 도메인 개체의 UI·모델(예: Project, Experience) |
| shared | 도메인을 모르는 공용 코드(UI 키트, 토큰, API 클라이언트, 유틸) |

**[제안]** 의존 방향은 위에서 아래로만 허용한다(위 레이어가 아래 레이어를 import). 같은 레이어의 슬라이스끼리는 서로 import하지 않는다.
각 슬라이스는 `index.ts`의 public API로만 외부에 노출하고 내부 파일을 직접 import하지 않는다.
서버 상태·권한·근거 규칙처럼 도메인 계약은 이 구조와 무관하게 [도메인 모델](../architecture/domain-model.md)을 따른다.

## Next.js와의 배치

### 출처 (확인일 2026-11-30)

- FSD Next.js 가이드: <https://feature-sliced.design/docs/guides/tech/with-nextjs>
- FSD 튜토리얼(레이어·import 규칙): <https://feature-sliced.design/docs/get-started/tutorial>
- Next.js 프로젝트 구조: <https://nextjs.org/docs/app/getting-started/project-structure>
- Next.js `src` 폴더: <https://nextjs.org/docs/app/api-reference/file-conventions/src-folder>

### 확인한 사실

**[확인]** FSD 가이드: 충돌을 피하려면 라우터와 관계없이 FSD의 `app`·`pages` 레이어 이름을 `_app`·`_pages`로 바꾼다. 가이드는 이 이름이 공식 린터와 호환된다고 적는다.
**[확인]** FSD 가이드: Next.js 폴더는 프로젝트 루트에 두는 편이 쉽지만 필수는 아니다. App Router의 라우트는 루트 `app/`, FSD 코드는 `src/`(`src/_app`, `src/_pages` 등)에 둔다. 라우트 파일은 얇게 두고 `export { ExamplePage as default, metadata } from '@/_pages/example';`처럼 재수출한다. FSD 가이드는 tsconfig 경로 설정 방법을 설명하지 않고 `@/` import 예시만 쓴다.
**[확인]** Next.js: `app`(App Router), `pages`(Pages Router), `src`(선택적 소스 폴더)는 최상위 폴더 규약이다. `src/app`·`src/pages`는 루트에 `app`·`pages`가 있으면 무시된다. `@/*` 같은 TypeScript paths를 쓰면 `tsconfig.json`의 `paths`에 `src/`를 넣어야 한다. 라우트는 `page`·`route` 파일이 있어야 공개되며, Next.js는 파일 배치에 대해 의견이 없다(unopinionated). 밑줄(`_folder`) 폴더는 `app` 안에서 라우팅에서 제외되는 private 폴더다.
**[확인]** FSD 튜토리얼: 모듈은 엄격히 아래 레이어의 슬라이스만 import할 수 있고, 같은 레이어의 페이지끼리는 서로 import하지 않으며, Shared는 슬라이스 없이 세그먼트만 가진다.

### 결정 — 하나의 배치

**[제안]** 소유자 확정 대기 없이 팀 규칙으로 채택한다(공식 FSD 가이드와 동일한 배치).

```text
apps/web/
  app/            Next.js 라우트(얇은 재수출만). 루트에 유지 — 이미 존재
  src/
    _app/         FSD app 레이어(provider, 전역 스타일, 토큰 연결)
    _pages/       FSD pages 레이어(화면 조합)
    widgets/ features/ entities/ shared/
  public/  next.config  tsconfig.json  (루트)
```

- 라우트 파일(`app/**/page.tsx`, `layout.tsx`)은 `@/_pages/...`·`@/_app/...`을 재수출하거나 import만 하고 로직을 갖지 않는다.
- `src/app`·`src/pages` 폴더는 만들지 않는다. 만들어도 루트 `app/`이 있으면 무시되므로 혼란만 생긴다.
- 경로 별칭: `tsconfig.json`에 `"paths": { "@/*": ["./src/*"] }`(`baseUrl` 없이 bundler 해석 사용, 현재 `moduleResolution: bundler`). **[확인]** 2026-11-30 [#234](https://github.com/zaewc/unfolding/issues/234): `paths`만으로 `pnpm build:web`(`next build`)과 `pnpm typecheck`가 `@/` 별칭을 해석했다. `baseUrl`과 별도 번들러 설정은 필요 없었다.
- 레이어 import는 `@/shared/...`, `@/entities/...` 형태의 별칭으로 하고 슬라이스 `index.ts`만 가리킨다.

### 대안과 트레이드오프 — **[추론]**

| 대안 | 장점 | 단점 |
| --- | --- | --- |
| 루트 `app/` + `src/_app`·`src/_pages` (채택) | 공식 FSD 가이드와 같음, 현재 `app/`을 옮기지 않음, 린터 호환 문서 있음 | `_` 접두 이름이 FSD 표준 이름과 다름, 두 곳(`app/`, `src/`)을 봐야 함 |
| `src/app`(라우트) + `src/_pages` | 모든 코드가 `src/` 아래 | 기존 `app/` 이동 필요, 루트에 `app/`이 남으면 `src/app`이 무시되는 함정 |
| FSD `pages` 레이어를 `pages/`로 사용 | 이름이 표준 | Next.js가 Pages Router로 해석(상단 확인 사실 참고) |
| 레이어를 `app/` 안에 colocate | 폴더 하나 | 라우팅 폴더에 도메인 코드가 섞이고 FSD 이름 충돌이 `app/app/`으로 남음 |

### 후속 이슈가 가정할 것

- **[확인]** 2026-11-30 마이그레이션 [#234](https://github.com/zaewc/unfolding/issues/234) 결과: 라우트 파일 `app/layout.tsx`·`app/page.tsx`는 `@/_app`·`@/_pages/home`을 재수출만 한다. 슬라이스는 `src/_pages/home`, `src/widgets/brand-bar`, `src/features/logout`·`sign-in`, `src/shared/api`이고 각각 `index.ts`가 공개 API다. `entities`는 쓸 슬라이스가 생길 때 만든다. `tsconfig`의 `include`는 `**/*.ts(x)`라 `src/**`를 이미 포함한다.
- **[확인]** 2026-11-30 결정(#234): `fonts.ts`·`globals.css`·`tokens.css`와 루트 레이아웃은 `src/_app`으로 옮겼다(전역 스타일·폰트는 app 레이어 책임). `icon.png`·`apple-icon.png`·`favicon.ico`는 Next.js 메타데이터 파일 규약이 `app/` 안 위치를 요구하므로 `app/`에 둔다. a11y 검사 스크립트는 `src/shared/a11y/axe.mjs`, 테스트는 `src/shared/api/api.test.ts`(슬라이스 옆 colocate)에 두고 `package.json` 스크립트 경로를 맞췄다.
- 린트 [#233](https://github.com/zaewc/unfolding/issues/233): 레이어 이름은 `_app`, `_pages`, `widgets`, `features`, `entities`, `shared`로 설정하고 `app/`(Next 라우트 폴더)은 레이어가 아닌 진입점으로 취급한다. 도구와 규칙은 #233에서 정한다.
- **[미결정]** `proxy.ts`·`instrumentation.ts` 위치: FSD 가이드는 루트의 `app/` 옆에 두라고 하고, Next.js는 `src`를 쓴다면 Proxy를 `src` 안에 두라고 한다(`app`을 `src`로 옮기는 경우를 가정한 문장으로 읽힌다 **[추론]**). 현재 파일이 없으므로 첫 도입 이슈에서 빌드로 확인한다.

## 기존 코드와 변경 절차

**[확인]** 2026-11-30 `apps/web`은 평평한 구조다(`app/screens.tsx`, `lib/`, `a11y/`). Next.js 16.4.6, `tsconfig.json`에 `paths`·`baseUrl` 없음, `src/` 없음.
**[제안]** 기존 코드는 새 작업이 닿을 때가 아니라 별도 이전 이슈에서 한꺼번에 옮긴다. 구조 변경은 [AGENTS.md](../../AGENTS.md)의 규칙대로 이슈 하나·PR 하나로 하고, 경계 검사 플러그인 같은 의존성은 PR에서 대안·유지보수·라이선스·크기를 정당화한다.
디자인 계약은 [공간 디자인 시스템](spatial-design-system.md)을 따르며 구조 규칙이 시각 계약을 바꾸지 않는다.

## 검증

### 경계 검사 도구 (#233)

**[확인]** 2026-11-30 결정: ESLint 코어 `no-restricted-imports`로 세 규칙을 강제한다. 새 의존성은 없다. 설정은 [`tools/lint/fsd-boundaries.mjs`](../../tools/lint/fsd-boundaries.mjs)이고 `tools/lint/eslint.config.mjs`가 불러오며 `pnpm lint`와 CI web 잡의 Lint 단계가 실행한다.

| 후보 | 확인한 사실 (npm 레지스트리·GitHub API, 2026-11-30) | 판단 |
| --- | --- | --- |
| ESLint 코어 `no-restricted-imports` | 이미 설치됨, 추가 의존성 0 | **채택** |
| `eslint-plugin-boundaries` | 7.4.5, MIT, 2026-11-25 배포, 마지막 push 2026-11-30, unpacked 약 119 KB, 의존성 6개, peer `eslint >=6` | 유지보수는 양호. 규칙을 모두 표현할 수 있으나 새 의존성이 필요 |
| `@feature-sliced/eslint-config` | 0.1.1, MIT, 2024-04-30 배포, 마지막 push 2024-10-17, README가 "WIP, beta" 표기, peer `eslint-plugin-import`·`eslint-plugin-boundaries` | 제외: 갱신 중단, `_app`·`_pages` 이름 미지원 **[추론]** |
| `@conarti/eslint-plugin-feature-sliced` | 2.0.1, ISC, 2026-09-18 배포, unpacked 약 180 KB, 의존성 3개, peer `eslint >=9` | 제외: 새 의존성, 레이어 이름 설정 가능 여부 미검증 |
| `dependency-cruiser` | 18.9.0, MIT, 2026-11-22 배포, unpacked 약 1.06 MB, 의존성 18개 | 제외: 별도 CLI·설정이 필요하고 가장 큼 |

**[확인]** 강제 범위: 아래로만 import(`_app` > `_pages` > `widgets` > `features` > `entities` > `shared`), 같은 레이어의 다른 슬라이스 import 금지, 슬라이스는 `@/<layer>/<slice>`(index.ts)로만 import. `app/`(Next.js 진입점)은 레이어가 아니므로 어느 레이어든 public API로만 import한다. 슬라이스 목록은 린트 실행 때 폴더에서 읽으므로 새 슬라이스는 설정 수정 없이 적용된다. 상대 import는 슬라이스 안(`슬라이스/세그먼트/파일`)에서만 허용한다: 슬라이스 루트 파일은 `..`를, 세그먼트 파일은 `../..`를 쓸 수 없다. `_app`과 `shared`는 슬라이스가 없는 레이어라 폴더 사이 import를 허용한다.
**[확인]** 2026-11-30 임시 위반 파일로 확인했다: 상위 레이어 import(별칭·상대), 같은 레이어 슬라이스 간 import(별칭·상대), `index.ts`를 건너뛴 깊은 import(`app/` 포함)는 모두 `pnpm lint`에서 실패했고 파일 삭제 후 현재 트리는 통과한다.
**[확인]** 한계: `import()` 동적 import와 `require`는 검사하지 않는다. 슬라이스 안에서 세그먼트를 더 깊게 중첩하면 상대 import가 막히므로 세그먼트는 평평하게 둔다. **[추론]** 위반이 늘거나 규칙이 복잡해지면 `eslint-plugin-boundaries`로 옮긴다.
**[확인]** 이 문서 자체의 CI 검사는 문서 형식에 한정된다.
