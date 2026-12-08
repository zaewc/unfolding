# 라우트 탐지 규칙 fixture

> **[확인]** #38 프레임워크별 진입점·Route 탐지 규칙의 긍정·부정 사례와 기대값.
> 규칙 데이터는 `crates/domain/src/analysis/extraction/route_rules.json`(`route-rules-v2`)에 있고, 사례는 프레임워크 디렉터리에 있다.
> 탐지기는 #37 추출 결과(import·심볼)와 adapters의 호출·바인딩 사실에 규칙을 적용한다. adapters의 사실 수집과 호출부 연결은 후속 PR이며 이 PR에는 호출자가 없다 (`crates/domain/src/analysis/extraction/routes.rs`).
> 공식 문서는 2026-12-04에 원문으로 다시 확인했다.

## 구성

- 규칙 데이터: 규칙마다 탐지 방식(`kind`), 요구 조건과 실패 사유, 적용 버전 범위, 출처 URL을 둔다. 규칙을 추가할 때 코드를 바꾸지 않는다.
- `<framework>/`: 소스 파일과 `expected.json`.
  - `routes`: 탐지되어야 하는 라우트(파일·줄·메서드·경로).
  - `ignored`: 라우트처럼 보이지만 규칙 조건을 못 채운 파일과 사유. 프로젝트에 해당 프레임워크 근거(manifest 선언 또는 import)가 있을 때만 보고한다.
  - `unsupported`: 탐지는 되지만 경로를 완전히 해석하지 못한 항목과 사유.

## 프레임워크별 확인 내역 (2026-12-04)

| 프레임워크 | 규칙 | 확인 내용 | 버전 범위 |
| --- | --- | --- | --- |
| Next.js | `nextjs-app-route` | route 파일이 `GET`·`POST`·`PUT`·`PATCH`·`DELETE`·`HEAD`·`OPTIONS`를 export. Version History에 "v13.2.0 Route Handlers are introduced" ([문서](https://nextjs.org/docs/app/api-reference/file-conventions/route)) | >=13.2.0 |
| Express | `express-method-call` | `app.METHOD`·`router.METHOD`. 인자 하나인 `app.get(name)`은 설정 조회라 라우트가 아니다 ([라우팅](https://expressjs.com/en/5x/guide/routing.html), [API](https://expressjs.com/en/5x/api/application/)) | 5.x |
| Axum | `axum-route-call` | `.route(path, get(h).post(g))`. 경로 파라미터는 `/{id}` ([docs.rs 0.8.9](https://docs.rs/axum/latest/axum/struct.Router.html)) | 0.8.x |
| FastAPI | `fastapi-decorator` | `@app.get(path)` 등 get·post·put·delete·options·head·patch·trace. `APIRouter(prefix=...)`와 `include_router(prefix=...)`가 최종 경로를 바꾼다 ([First Steps](https://fastapi.tiangolo.com/tutorial/first-steps/), [Bigger Applications](https://fastapi.tiangolo.com/tutorial/bigger-applications/)) | [미결정] 문서에 버전 표기 없음 |

- **[미결정]** Next.js에서 같은 세그먼트에 `page`와 `route`를 둘 수 없다는 제약은 이번 확인 페이지에 없었다. 탐지기는 이 제약에 기대지 않는다.

## 긍정·부정 사례 설계

- 긍정: 메서드가 여러 개인 Next.js 동적 라우트, Express app과 router 둘 다, Axum 두 라우트, FastAPI 경로 파라미터.
- 부정: 메서드 export가 없는 `route.ts`, `app/` 밖의 `route.ts`, `page.tsx`, express를 import하지 않은 `Map.get`, axum을 import하지 않은 `HashMap.get`, FastAPI 인스턴스가 아닌 `cache.get`.
- 불완전: `APIRouter(prefix=...)`는 prefix를 해석하지 않으므로 `unsupported`로 둔다.
- 수신 객체: 호출 위치에서 보이는 가장 안쪽 스코프의 바인딩으로 판단한다. 매개변수·다른 모듈 값·모호한 바인딩이면 `receiver_binding_unresolved`(Axum은 `router_receiver_not_resolved`)로 `unsupported`에 둔다. Axum은 수신 객체가 `Router::new()`에서 왔고 메서드 라우터 함수가 `axum::routing`에서 왔다는 `use` 근거가 있어야 확정한다 (`method_router_not_resolved`). 스코프 해석은 `routes.rs`의 `innermost_scope_binding_wins_and_parameters_are_unknown`이 다루고, Axum `use` 근거를 포함한 구문 트리 사례는 adapters 후속 PR에서 추가한다.
- manifest 선언만 있고 import·등록이 없으면 Route를 만들지 않고 `frameworks[].status = manifest_only`로 보고한다.

## 검증 상태

- **[제안]** 네 프레임워크의 `routes`·`ignored`·`unsupported` fixture 비교 테스트는 구문 트리에서 호출·바인딩 사실을 모으는 adapters 후속 PR(#38)에서 추가한다. 이 PR은 규칙 데이터와 domain 탐지기의 인라인 테스트(`routes.rs`)만 포함하며, fixture 비교는 아직 실행되지 않는다.
- 사례는 최소 형태다. 라우트 그룹 외의 Next.js 규칙(병렬·가로채기 라우트), 미들웨어 체인, 다중 파일 마운트(`app.use(prefix, router)`, `include_router`, `Router::nest`)의 prefix 결합은 후속이다.
