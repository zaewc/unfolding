# 라우트 탐지 규칙 fixture

> **[제안]** #38 프레임워크별 진입점·Route 탐지 규칙의 데이터와 긍정·부정 사례.
> 규칙 데이터는 `rules.json`에 있고, 사례는 프레임워크 디렉터리에 있다. 탐지기 구현은 아직 없다.
> **[확인]** 2026-11-28에 웹 검색으로 공식 문서 요약을 확인했다. 검색 결과 요약만 봤고 원문 전체를 읽지는 않았다.
> 세부 동작은 구현 PR에서 원문을 다시 확인하고 날짜를 갱신한다.

## 구성

- `rules.json`: 규칙 `route-rules-v1`. 규칙마다 탐지 방법, 경로 추출, 적용 버전 범위, 출처 URL을 둔다.
- `<framework>/`: 소스 파일과 `expected.json`.
  - `routes`: 탐지되어야 하는 라우트(파일·줄·메서드·경로).
  - `ignored`: 라우트로 보면 안 되는 파일과 사유.
  - `unsupported`: 탐지는 되지만 경로를 완전히 해석하지 못한 항목과 사유.

## 프레임워크별 확인 내역

| 프레임워크 | 규칙 | 확인 내용 | 버전 범위 |
| --- | --- | --- | --- |
| Next.js | `nextjs-app-route` | route 파일이 HTTP 메서드 이름을 export. 같은 세그먼트에 page와 route를 둘 수 없음 | [미결정] |
| Express | `express-method-call` | `app.get`, `router.post` 형태. 공식 5.x 라우팅 가이드 | 5.x |
| Axum | `axum-route-call` | `Router::new().route(path, get(handler))` 형태. docs.rs 최신 0.8.9 | 0.8.x |
| FastAPI | `fastapi-decorator` | `@app.get(path)` 데코레이터. 튜토리얼 First Steps | [미결정] |

## 긍정·부정 사례 설계

- 긍정: 메서드가 여러 개인 Next.js 동적 라우트, Express app과 router 둘 다, Axum 두 라우트, FastAPI 경로 파라미터.
- 부정: 메서드 export가 없는 `route.ts`, `app/` 밖의 `route.ts`, `page.tsx`, express를 import하지 않은 `Map.get`, axum을 쓰지 않은 `HashMap.get`, FastAPI 인스턴스가 아닌 `cache.get`.
- 불완전: `APIRouter(prefix=...)`는 prefix를 해석하지 않으므로 `unsupported`로 둔다.

## 검증 상태

- **[추론]** 이 fixture를 소비하는 테스트는 아직 없다. 탐지기 구현과 함께 연결한다.
- 사례는 최소 형태다. 실제 프로젝트의 복잡한 구조(라우트 그룹, 미들웨어 체인, 다중 파일 마운트)는 후속 사례로 추가한다.
