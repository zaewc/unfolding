# 라우트 탐지 규칙 fixture

> **[확인]** #38 프레임워크별 진입점·Route 탐지 규칙의 긍정·부정 사례와 기대값.
> 규칙 데이터는 `crates/domain/src/analysis/extraction/route_rules.json`(`route-rules-v3`)에 있고, 사례는 프레임워크 디렉터리에 있다.
> 탐지기는 #37 추출 결과(import·심볼)와 adapters의 호출·바인딩 사실에 규칙을 적용한다 (`crates/domain/src/analysis/extraction/routes.rs`). 사실은 `crates/adapters/src/analysis/syntax/facts.rs`가 #37과 같은 한 번의 파싱(`extract_all`)에서 모은다. 분석 파이프라인에서 `detect_routes`를 부르는 곳은 아직 없다. `declared`는 `(manifest 경로, 의존성 이름)`이다.
> 공식 문서는 2026-12-04에 원문으로 다시 확인했고, 마운트 prefix(#408·#429) 부분은 2026-12-09에 확인했다.
> 마운트 prefix는 같은 파일의 마운트와, #37 import 간선으로 따라간 다른 파일의 마운트(Express·FastAPI 라우터 값, Axum 함수가 돌려주는 `Router`)를 결합한다.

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

### Next.js 병렬·가로채기 세그먼트 (#409, 2026-12-09 확인)

- **[확인]** 병렬 라우트 슬롯 `@folder`는 "**not** route segments and do not affect the URL structure"이며, 슬롯은 부모 layout에 prop으로 넘어가 page와 합쳐 렌더된다 ([Parallel Routes](https://nextjs.org/docs/app/api-reference/file-conventions/parallel-routes), lastUpdated 2026-12-03).
- **[확인]** 가로채기 세그먼트는 `(.)` 같은 수준, `(..)` 한 수준 위, `(..)(..)` 두 수준 위, `(...)` 루트 `app` 기준이다. 기준은 파일 시스템이 아니라 route segment라서 `@slot` 폴더는 세지 않는다. 소프트 내비게이션에서만 가로채고, 새로고침·공유 URL에서는 원래 경로가 렌더된다 ([Intercepting Routes](https://nextjs.org/docs/app/api-reference/file-conventions/intercepting-routes), lastUpdated 2026-10-14).
- **[미결정]** 두 문서와 [route.js](https://nextjs.org/docs/app/api-reference/file-conventions/route)(lastUpdated 2026-12-01) 모두 슬롯이나 가로채기 세그먼트 아래의 `route.ts`(Route Handler)를 다루지 않는다. 예시는 모두 `page`·`layout`·`default`다.
- **[추론]** 그래서 Route Handler로 확정할 수 없다. 탐지기는 세그먼트 이름이 `@`로 시작하면 `parallel_slot_not_route`, `(.)`·`(..)`·`(...)`로 시작하면 `intercepting_segment_not_route`로 `ignored`에 남기고 URL을 만들지 않는다. 접두사와 사유는 규칙 데이터의 `segment_reasons`에 있다. 공식 문서가 허용을 밝히면 `@slot`은 URL에서 빼는 쪽으로 바꾼다.

## 긍정·부정 사례 설계

- 긍정: 메서드가 여러 개인 Next.js 동적 라우트, Express app과 router 둘 다, Axum 두 라우트, FastAPI 경로 파라미터.
- 부정: 메서드 export가 없는 `route.ts`, `app/` 밖의 `route.ts`, `page.tsx`, 병렬 슬롯(`@analytics`)·가로채기 세그먼트(`(..)photo`) 아래의 `route.ts`, express를 import하지 않은 `Map.get`, axum을 import하지 않은 `HashMap.get`, FastAPI 인스턴스가 아닌 `cache.get`.
- 마운트(#408): 같은 파일에서 붙인 라우터는 prefix를 결합한다 (Express `app.use("/api", router)`, FastAPI `APIRouter(prefix="/users")` + `include_router(users, prefix="/api")`, Axum `let api = Router::new().route(..)` + `.nest("/api", api)`). 한 라우터를 여러 곳에 붙이면 경로마다 Route를 만든다.
- 해석 불가: prefix가 문자열 상수가 아니거나(`app.use(base, admin)`, `APIRouter(prefix=ADMIN_PREFIX)`, `.nest(prefix, stats)`), 붙인 쪽 바인딩을 확정할 수 없거나, 순환 마운트면 `mount_prefix_not_resolved`(FastAPI는 `router_prefix_not_resolved`)로 `unsupported`에 둔다. 중첩·두 곳 마운트·순환은 adapters의 `same_file_mounts_join_prefixes`가 다룬다.
- 다른 파일 마운트(#429): 마운트 인자가 import한 이름·`require("./m")`·모듈 속성(`users.router`)이면 #37 그래프 간선(파일·import 줄)으로 대상 파일을 찾고, 그 파일이 그 이름으로 내보낸 바인딩과 라우트 수신 객체를 맞춘다. 내보내기는 `module.exports = r`(→ `require`), `export default r`·`export { r }`·`export const r`(→ ESM import 이름), Python 최상위 대입(→ `from m import r`, 서브모듈 import + `m.r`)이다.
  - **[확인]** Express 라우팅 가이드의 `express.Router` 예: `module.exports = router` + `const birds = require('./birds')` + `app.use('/birds', birds)`, ESM은 `export default router` + `import birds from './birds'` ([라우팅](https://expressjs.com/en/5x/guide/routing.html), 2026-12-09).
  - **[확인]** FastAPI Bigger Applications: `from .routers import items, users` 뒤 `app.include_router(users.router)`, `include_router(admin.router, prefix="/admin")`. 같은 이름 `router`를 두 번 import하면 뒤 것이 앞 것을 덮는다고 설명한다 ([Bigger Applications](https://fastapi.tiangolo.com/tutorial/bigger-applications/), 2026-12-09).
  - fixture: Express `items.js`(인라인 `require`), `orders.js`(`require` 변수, `/api` 라우터 아래 중첩), FastAPI `items.py`(`from items import router as items_router`), `api/orders.py`(`from api import orders` + `orders.router`).
  - 따라갈 수 없음 → `unsupported`(`mount_prefix_not_resolved`, FastAPI `router_prefix_not_resolved`): 동적 `require(name)`·해석 못 한 import·같은 지역 이름의 여러 import를 붙이는 마운트가 있으면 다른 모듈이 import할 수 있는 라우터 전부, 대상 파일은 알지만 내보낸 이름을 못 찾으면(`exports.router = r`, 재내보내기, `require` 결과의 속성) 그 파일의 라우터 전부, 파일 사이 순환 마운트. fixture `legacy.js`와 adapters의 `cross_file_mounts_follow_the_import_graph`가 다룬다.
  - **[추론]** CommonJS `module.exports`와 ESM `default`는 서로 맞추지 않는다(상호 운용 규칙이 런타임·번들러 설정에 따라 다르다). 맞지 않으면 대상 파일의 라우터가 `unsupported`다.
  - **[추론]** Python은 최상위 대입 전부를 내보내기로 보므로, 따라갈 수 없는 `include_router`가 있으면 `FastAPI()` 앱처럼 붙일 수 없는 최상위 객체의 Route도 `unsupported`가 된다.
- Axum 다른 모듈 `nest`(#429): Rust 함수의 꼬리 식(`;` 없는 마지막 식)이 `Router::new()..` 체인·`Router::new()` 그 자체이거나 `let` 변수면, 그 Router를 함수 이름으로 내보낸 것으로 본다. `.nest("/v1", api::routes())`(`mod api;`·`use crate::api;`)와 `.nest("/v1", routes())`(`use crate::api::routes [as r];`, import가 없으면 같은 파일 최상위 함수, `use self::routes as r;`도 같은 파일 함수)를 #37 그래프 간선으로 따라가 prefix를 잇는다. fixture `src/api.rs`(`/v1/orders`)와 adapters의 `axum_nest_follows_functions_across_modules`·`axum_nest_resolves_function_returning_router_new`·`axum_nest_resolves_self_use_alias`가 다룬다. `let api = ..` 같은 값 바인딩은 `api::routes()`의 모듈 경로를 가리지 않는다(`axum_nest_value_binding_does_not_shadow_module_path`).
  - **[확인]** `Router::nest` 문서 예: `api_routes`의 `/users/{id}`를 `.nest("/api", api_routes)`로 붙이면 `GET /api/users/{id}`, 함수가 돌려주는 Router를 `.nest("/api", routes(AppState {}))`로 붙인다 ([docs.rs axum 0.8.9](https://docs.rs/axum/latest/axum/struct.Router.html), 2026-12-09).
  - 따라갈 수 없음 → `mount_prefix_not_resolved`: `nest` 인자가 메서드 호출(`s.build()`)·매크로·`crate::a::b()` 같은 세 구간 이상 경로·glob import로만 보이는 이름·다른 함수 결과를 그대로 돌려주는 함수(`fn build() -> Router { inner() }`)·같은 이름 후보가 여럿인 함수·블록 안 같은 이름 `fn`이 가린 호출(`axum_nest_nested_fn_shadows_top_level_fn`)·`merge`/`nest`를 품은 인라인 `Router::new()` 체인이면, 함수가 돌려주는 Router 전부가 `unsupported`다. 순환은 깊이 한도로 끊는다.
  - **[추론]** 함수가 돌려주지 않는 함수 안 `let` Router는 다른 모듈이 부를 수 없어 이런 마운트의 영향을 받지 않는다. 꼬리 식으로 돌려주는 `let` Router는 함수 이름으로 내보내므로 마운트 prefix를 잇고, 따라갈 수 없는 `nest`가 있으면 `unsupported`가 된다. impl 메서드·중첩 함수가 돌려주는 Router는 이름으로 찾을 수 없어, 따라갈 수 없는 `nest`가 있으면 `unsupported`, 없으면 자기 경로로 남는다. `merge`는 마운트가 아니어서 `merge`로 합친 다른 모듈 Router에는 prefix를 붙이지 않는다.
- **[추론]** 어디서도 붙이지 않는 라우터는 자기 prefix만 붙인 경로로 보고한다. Express·FastAPI에서 함수가 만들어 돌려주는 라우터(`app.use("/x", makeRouter())`)처럼 마운트 인자가 호출이면 따라가지 않으므로 실제 URL에 prefix가 더 붙을 수 있다.
- 앱 루트: 경로 안의 앱 디렉터리 후보(`app/`·`src/app/`)를 모두 본다. `next`를 선언한 manifest(`package.json`)가 있는 디렉터리를 루트로 하는 후보가 있으면 그것을 쓰고, 없으면 후보들의 URL 경로가 모두 같을 때만 확정한다. 확정하지 못하면 가장 깊은 후보의 경로로 `unsupported`(`app_root_unresolved`)에 둔다. fixture의 `packages/app/src/app/api/route.ts`는 manifest 근거가 없어 이 경우이고, manifest가 있으면 `/api`가 되는 사례는 `routes.rs`의 `a_nested_app_root_comes_from_the_manifest_that_declares_next`가 다룬다 (#406).
- 수신 객체: 호출 위치에서 보이는 가장 안쪽 스코프의 바인딩으로 판단한다. 매개변수·다른 모듈 값·모호한 바인딩이면 `receiver_binding_unresolved`(Axum은 `router_receiver_not_resolved`)로 `unsupported`에 둔다. Axum은 수신 객체가 `Router::new()`에서 왔고 메서드 라우터 함수가 `axum::routing`에서 왔다는 `use` 근거가 있어야 확정한다 (`method_router_not_resolved`). 스코프 해석은 `routes.rs`의 `innermost_scope_binding_wins_and_parameters_are_unknown`이, Axum `use` 근거를 포함한 구문 트리 사례는 adapters의 `route_receivers_resolve_by_scope_and_router_evidence`가 다룬다.
- manifest 선언만 있고 import·등록이 없으면 Route를 만들지 않고 `frameworks[].status = manifest_only`로 보고한다.

## 검증 상태

- **[확인]** adapters의 `analysis::syntax::tests::route_fixtures_match_expected`가 #37 추출(`extract_all`) 결과로 네 프레임워크의 `routes`·`ignored`·`unsupported`를 비교한다 (2026-12-09, [CI](https://github.com/zaewc/unfolding/actions/runs/48202268546)).
- 수신 객체 스코프: 구조 분해 매개변수·선언과 Rust 함수·클로저 매개변수도 생성자를 모르는 바인딩으로 바깥 이름을 가리고, `var`는 가장 가까운 함수(없으면 프로그램) 스코프다 (`parameters_shadow_and_var_is_function_scoped`).
- 이 테스트와 사실 수집 코드는 PR #354에서 작성됐지만, #354가 이미 `main`에 합쳐진 #353 브랜치로 머지되어 `main`에 들어가지 않았다. #373은 domain 규칙만 다시 넣었고, 이 변경이 adapters 쪽을 옮긴다.
- 병렬·가로채기 세그먼트의 `(.)`·`(..)`·`(..)(..)`·`(...)`·`@slot` 사례는 `routes.rs`의 `next_parallel_and_intercepting_segments_are_not_routes`가 다룬다.
- 사례는 최소 형태다. 미들웨어 체인, Express·FastAPI 함수가 돌려주는 라우터, Axum `merge`, 재내보내기(`export { default } from`)를 거친 마운트는 후속이다.
- import 이름 해석(#407): adapters가 TS/JS 생성자 표기의 첫 구간을 최상위 import의 원본으로 바꿔 적는다. 기본·네임스페이스 import(`import createApp from "express"`, `import * as ex from "express"`)는 모듈 이름(`express`), 이름 import(`import { Router as R } from "express"`)는 `express.Router`가 된다. 다른 모듈의 같은 이름(`import { Router } from "other"`)은 `other.Router`라서 `receiver_not_express_instance`로 남는다 (`express_constructors_resolve_through_import_aliases`). `require`로 받은 별칭(`const createApp = require("express")`)은 해석하지 않는다.
