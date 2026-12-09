# 라우트 탐지 규칙 fixture

> **[확인]** #38 프레임워크별 진입점·Route 탐지 규칙의 긍정·부정 사례와 기대값.
> 규칙 데이터는 `crates/domain/src/analysis/extraction/route_rules.json`(`route-rules-v3`)에 있고, 사례는 프레임워크 디렉터리에 있다.
> 탐지기는 #37 추출 결과(import·심볼)와 adapters의 호출·바인딩 사실에 규칙을 적용한다 (`crates/domain/src/analysis/extraction/routes.rs`). 사실은 `crates/adapters/src/analysis/syntax/facts.rs`가 #37과 같은 한 번의 파싱(`extract_all`)에서 모은다. 분석 파이프라인에서 `detect_routes`를 부르는 곳은 아직 없다.
> 공식 문서는 2026-12-04에 원문으로 다시 확인했고, 마운트 prefix(#408) 부분은 2026-12-09에 확인했다.
> 마운트 prefix는 같은 파일 안의 마운트 호출만 따라간다. 다른 파일에서 만든 라우터를 붙이는 경우는 후속이다.

## 구성

- 규칙 데이터: 규칙마다 탐지 방식(`kind`), 요구 조건과 실패 사유, 적용 버전 범위, 출처 URL을 둔다. 규칙을 추가할 때 코드를 바꾸지 않는다.
- `<framework>/`: 소스 파일과 `expected.json`.
  - `routes`: 탐지되어야 하는 라우트(파일·줄·메서드·경로).
  - `ignored`: 라우트처럼 보이지만 규칙 조건을 못 채운 파일과 사유. 프로젝트에 해당 프레임워크 근거(manifest 선언 또는 import)가 있을 때만 보고한다.
  - `unsupported`: 탐지는 되지만 경로를 완전히 해석하지 못한 항목과 사유.
- 규칙의 `mount`: 라우터를 붙이는 호출(`method`), prefix 키워드 인자(`prefix_kwarg`, 없으면 첫 인자), 라우터 생성자의 자기 prefix(`receiver_kwarg`), 그대로 잇기(`literal_join`), 해석 불가 사유(`reason`).

## 프레임워크별 확인 내역 (2026-12-04)

| 프레임워크 | 규칙 | 확인 내용 | 버전 범위 |
| --- | --- | --- | --- |
| Next.js | `nextjs-app-route` | route 파일이 `GET`·`POST`·`PUT`·`PATCH`·`DELETE`·`HEAD`·`OPTIONS`를 export. Version History에 "v13.2.0 Route Handlers are introduced" ([문서](https://nextjs.org/docs/app/api-reference/file-conventions/route)) | >=13.2.0 |
| Express | `express-method-call` | `app.METHOD`·`router.METHOD`. 인자 하나인 `app.get(name)`은 설정 조회라 라우트가 아니다. `app.use([path,] router)`는 라우터를 `path`(기본 `/`) 아래 붙이고, `path`는 문자열·패턴·정규식·배열일 수 있다 ([라우팅](https://expressjs.com/en/5x/guide/routing.html), [API](https://expressjs.com/en/5x/api/application/), 2026-12-09) | 5.x |
| Axum | `axum-route-call` | `.route(path, get(h).post(g))`. 경로 파라미터는 `/{id}`. `.nest("/api", r)`는 `r`의 경로 앞에 prefix를 붙이고, 중첩 라우터의 `/`는 `/api` 자체에 맞는다 ([docs.rs 0.8.9](https://docs.rs/axum/latest/axum/struct.Router.html), 2026-12-09) | 0.8.x |
| FastAPI | `fastapi-decorator` | `@app.get(path)` 등 get·post·put·delete·options·head·patch·trace. `APIRouter(prefix="/items")`의 `@router.get("/")`는 `/items/`이고, `include_router(router, prefix=...)`는 그 앞에 prefix를 더한다. 두 prefix를 함께 쓴 예는 문서에 없어 **[추론]** include prefix + 라우터 prefix + 경로 순으로 잇는다 ([First Steps](https://fastapi.tiangolo.com/tutorial/first-steps/), [Bigger Applications](https://fastapi.tiangolo.com/tutorial/bigger-applications/)) | [미결정] 문서에 버전 표기 없음 |

- **[미결정]** Next.js에서 같은 세그먼트에 `page`와 `route`를 둘 수 없다는 제약은 이번 확인 페이지에 없었다. 탐지기는 이 제약에 기대지 않는다.

## 긍정·부정 사례 설계

- 긍정: 메서드가 여러 개인 Next.js 동적 라우트, Express app과 router 둘 다, Axum 두 라우트, FastAPI 경로 파라미터.
- 부정: 메서드 export가 없는 `route.ts`, `app/` 밖의 `route.ts`, `page.tsx`, express를 import하지 않은 `Map.get`, axum을 import하지 않은 `HashMap.get`, FastAPI 인스턴스가 아닌 `cache.get`.
- 마운트(#408): 같은 파일에서 붙인 라우터는 prefix를 결합한다 (Express `app.use("/api", router)`, FastAPI `APIRouter(prefix="/users")` + `include_router(users, prefix="/api")`, Axum `let api = Router::new().route(..)` + `.nest("/api", api)`). 한 라우터를 여러 곳에 붙이면 경로마다 Route를 만든다.
- 해석 불가: prefix가 문자열 상수가 아니거나(`app.use(base, admin)`, `APIRouter(prefix=ADMIN_PREFIX)`, `.nest(prefix, stats)`), 붙인 쪽 바인딩을 확정할 수 없거나, 순환 마운트면 `mount_prefix_not_resolved`(FastAPI는 `router_prefix_not_resolved`)로 `unsupported`에 둔다. 중첩·두 곳 마운트·순환은 adapters의 `same_file_mounts_join_prefixes`가 다룬다.
- **[추론]** 이 파일에서 붙이는 곳이 없는 라우터는 자기 prefix만 붙인 경로로 보고한다. 다른 파일에서 붙이면 실제 URL에 prefix가 더 붙을 수 있다.
- 수신 객체: 호출 위치에서 보이는 가장 안쪽 스코프의 바인딩으로 판단한다. 매개변수·다른 모듈 값·모호한 바인딩이면 `receiver_binding_unresolved`(Axum은 `router_receiver_not_resolved`)로 `unsupported`에 둔다. Axum은 수신 객체가 `Router::new()`에서 왔고 메서드 라우터 함수가 `axum::routing`에서 왔다는 `use` 근거가 있어야 확정한다 (`method_router_not_resolved`). 스코프 해석은 `routes.rs`의 `innermost_scope_binding_wins_and_parameters_are_unknown`이, Axum `use` 근거를 포함한 구문 트리 사례는 adapters의 `route_receivers_resolve_by_scope_and_router_evidence`가 다룬다.
- manifest 선언만 있고 import·등록이 없으면 Route를 만들지 않고 `frameworks[].status = manifest_only`로 보고한다.

## 검증 상태

- **[확인]** adapters의 `analysis::syntax::tests::route_fixtures_match_expected`가 #37 추출(`extract_all`) 결과로 네 프레임워크의 `routes`·`ignored`·`unsupported`를 비교한다 (2026-12-09, [CI](https://github.com/zaewc/unfolding/actions/runs/48202268546)).
- 수신 객체 스코프: 구조 분해 매개변수·선언과 Rust 함수·클로저 매개변수도 생성자를 모르는 바인딩으로 바깥 이름을 가리고, `var`는 가장 가까운 함수(없으면 프로그램) 스코프다 (`parameters_shadow_and_var_is_function_scoped`).
- 이 테스트와 사실 수집 코드는 PR #354에서 작성됐지만, #354가 이미 `main`에 합쳐진 #353 브랜치로 머지되어 `main`에 들어가지 않았다. #373은 domain 규칙만 다시 넣었고, 이 변경이 adapters 쪽을 옮긴다.
- 사례는 최소 형태다. 라우트 그룹 외의 Next.js 규칙(병렬·가로채기 라우트), 미들웨어 체인, 다른 파일에서 만든 라우터의 마운트 prefix 결합(#37 import 관계로 추적)은 후속이다.
- 후속: Express 생성자를 별칭·이름으로 가져오는 경우(`import createApp from "express"`, `import { Router } from "express"`)는 import 바인딩 해석이 필요해 아직 `receiver_not_express_instance`로 남는다. 하위 디렉터리 앱(`packages/app/src/app/api/route.ts`)의 앱 루트 판별도 후속이다.
