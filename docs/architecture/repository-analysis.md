# 저장소 분석과 증분 갱신

> **[제안]** 결정적 추출 → 근거 기반 AI 해석 → 검증 → 사용자 확인 → 학습 갱신 파이프라인.
> 범위: 최초/증분 분석 계약·게시 snapshot 저장(최초 job은 manifest·routes·파일 목록 단계 결과와, AI 단계가 설정되면 기능·기술 후보·기술 버전 연결 포함)·게시 조건과 분석 job 중복 방지 키(#606)·캐시·예외 처리. 지원 언어·성능·정확도는 실험 전이며, 파일 요약 캐시 적중률만 골든 이력으로 쟀다. Go import 그래프는 한 저장소의 간선·외부 import 개수만 로컬에서 봤고 정확도는 재지 않았다.
> 기준: PRD R03–R06·R10·R14, [도메인 모델](domain-model.md).

## 최초 분석 계약

**[제안]** 입력은 검증된 project 권한·선택 branch·고정 target SHA·허용 범위·
analyzer/config 버전이다. 저장소 내용은 전부 데이터이며 지시문으로 사용하지 않는다.

| 단계 | 입력 | 출력·검증 |
| --- | --- | --- |
| 1. 범위 고정 | repo ID·권한·target SHA | 파일 inventory·크기·언어·제외 사유; 읽기 중 branch head 이동과 분리 |
| 2. 안전한 수집 | 해당 SHA의 tree/blob | 텍스트·manifest·lockfile·AST 후보; secret/개인정보 필터·실패 범위 |
| 3. 결정적 추출 | 지원 언어 parser와 파일 | 진입점·import·route·심볼·스키마·테스트·참조 graph; 미지원 구문은 unknown |
| 4. 기능/기술 해석 | 필요한 근거 묶음만 | 기능 후보·실사용 기술·흐름·근거 수준·대안 해석 |
| 5. 교차 검증 | 후보와 원본 범위 | 경로·blob·범위 존재, 심볼 매칭, 주장별 근거 충족; 실패 결과 격리 |
| 6. 결과 확인 | 검증된 snapshot 후보 | 사용자 수용·기각·annotation; 정정과 코드 사실 분리 |
| 7. 학습 생성 | 승인/검증된 기능·기술·개념 | 경로·모듈·새 LessonVersion; 별도 콘텐츠 검증 후 게시 |

**[제안]** 실행 파일·패키지 스크립트·빌드·테스트·저장소 제공 도구를 실행하지 않는다.
수집 시 symlink를 따라 범위 밖으로 나가지 않고, 바이너리·vendor·생성물·submodule·LFS는
명시적으로 제외하거나 지원 범위를 별도 표시한다. 압축·파일 수·깊이·크기 제한은 수집 전에 적용한다.
최대 규모 수치는 벤치마크로 정하며, 초과 시 조용한 잘림 대신 부분 분석 동의를 받는다.

**게시 snapshot 저장 (#428).** **[확인]** 2026-12-10 zaewc가 #114 코멘트에서 테이블 구성, 포인터 분리, 모든 읽기의 `guard_project` 경유를 승인했다.
보관은 #101 결정(파생 데이터는 차단 즉시 읽기 차단, 5일 안 삭제, #588)을 따른다.
**[제안]** [migration](../../crates/adapters/migrations/20261210130000_create_analysis_snapshots.sql)은 `analysis_snapshots`(project·SHA·분석기 버전·설정 hash로 식별, 내용 불변),
단계별 결과 `analysis_snapshot_results`(계약 버전과 jsonb, 1 MiB 제한), "현재 게시" 포인터 `analysis_publications`(`projects`와 분리)를 둔다.
기능·기술 후보 `analysis_candidates`는 [별도 migration](../../crates/adapters/migrations/20261213100000_create_analysis_candidates.sql)(#301)으로 있고, snapshot과 함께 만들어 바꾸지 않으며 코드 발췌 원문 없이 근거 참조만 `detail`에 둔다.
[저장 adapter](../../crates/adapters/src/analysis_snapshots.rs)의 게시·읽기는 모두 `guard_project`를 거치고, 게시는 한 트랜잭션이라 실패하거나 generation이 바뀌면 이전 게시가 남는다.
네 테이블 모두 `projects` 삭제와 함께 지워진다(#67). **[확인]** 2026-12-14: 후보 행도 포함된다. `analysis_candidates`가 snapshot을 `ON DELETE CASCADE`로 가리키고, [테스트](../../crates/adapters/tests/analysis_snapshots.rs)(`deleting_the_project_cascades_to_every_snapshot_row`)가 후보 행을 넣은 프로젝트를 지운 뒤 네 테이블이 모두 비는지 확인한다. 차단 후 정리(`purge_blocked`)는 snapshot을 지우므로 후보도 같은 FK로 지워진다(**[추론]**, 이 경로의 후보 행은 테스트로 확인하지 않았다). 차단 시작 시각은 상태 전이와 같은 트랜잭션에서 DB trigger가 기록하고 재활성화 때 지운다. `purge_blocked`는 활성이 아닌 상태(삭제됨 포함)로 기한이 지난 프로젝트의 snapshot을 지운다. **[확인]** 2026-12-17 #560: 같은 차단 시계로 `file_summaries`(암호화 요약)와 `review_overrides`(소스 파생 `seen_name` 포함)도 `purge_once`에서 지운다. 규칙은 `learning_paths::purge_blocked`와 같다(차단이 기한보다 오래되었거나 게시가 이미 지워졌으면 삭제, 활성·재활성·기한 전은 유지). override는 사용자 결정 이력이지만 가리키는 후보가 snapshot과 함께 사라지고 `seen_name`이 소스 파생 텍스트라 일부만 비우지 않고 행째 지우기로 했다 **[제안]**(오너 위임 결정, 2026-12-17). 근거: `crates/adapters/tests/analysis_snapshots.rs`.
이 정리는 worker의 주기 정리에서 3.5일 기한으로 돈다. 정리 주기가 최대 하루이고 정리 한 번의 실행 시간·지연에 12시간을 남기므로, worker가 돌고 정리가 성공하는 동안 삭제는 차단 후 5일 안에 끝난다(#588). 목표이며 보장이 아니다.
**[제안]** [`analysis_initial` job](../../crates/app/src/analysis_initial.rs)은 고정 SHA 소스를 작업 공간에 가져와 `manifest`·`routes` 단계 결과(AI 단계가 설정되면 후보도, 아래 #500 2단계)를 담아 게시한다. 게시 트랜잭션에서 job fence도 함께 확인하고, 작업 공간은 handler가 끝나면 지운다.
**[확인]** `manifest` 단계(#401, 2026-12-13 코드 확인): [`manifest_stage`](../../crates/adapters/src/analysis/manifest_stage.rs)가 작업 공간의 manifest·lockfile을 inventory(#35)에 통과시킨 뒤 `manifest::extract`(#36)에 넘기고, `analysis_snapshot_results`에 단계 `manifest`·`schema_version` `manifest-v1`로 `{manifests, dependencies, unsupported}`를 저장한다. 새 migration은 없다. `unsupported`와 inventory가 제외한 파일(크기 초과·secret 파일 이름 등)은 결과에 남겨 조용히 버리지 않는다. 파일은 데이터로만 읽고 symlink는 따라가지 않으며 아무것도 실행하지 않는다. 결과가 1 MB를 넘으면 자르지 않고 job을 실패시킨다. 단계가 늘어 `ANALYZER_VERSION`을 올렸다(manifest 단계에서 `analysis-v1`, routes 단계에서 `analysis-v2`).
**[확인]** `routes` 단계(#405, 2026-12-13 코드·통합 테스트 확인): [`route_stage`](../../crates/adapters/src/analysis/route_stage.rs)가 작업 공간의 지원 언어 소스를 inventory(#35)의 `masked_content`로 `extract_all`(#37)에 한 번만 파싱시켜 `detect_routes`(#38)에 넘기고, 단계 `routes`·`schema_version` `route-rules-v3`(규칙 묶음 버전)로 `{routes, ignored, unsupported, frameworks}`를 저장한다. manifest 단계의 `indirect`가 아닌 의존성 `(manifest 경로, 이름)`을 `declared`로 넘기므로 선언만 있는 프레임워크는 `manifest_only`로 남는다(fixture 테스트). 새 migration은 없고 결과가 1 MB를 넘으면 job을 실패시킨다. **[미결정]** 크기 초과·UTF-8이 아닌 소스와 inventory 제외 파일은 manifest 단계와 달리 결과에 남기지 않는다(조용히 버리는 범위). 기록 방식은 소비자(#43) 요구가 정해진 뒤 정한다. `unsupported`는 Route 규칙이 본 범위만 담는다(**[추론]**). 소비자(#43 기능 매핑)는 아직 읽지 않는다.
**[확인]** 2026-12-22 #500 PR B 1단계: [`routes_and_graph`](../../crates/adapters/src/analysis/graph_stage.rs)가 route 결과·모듈 그래프와 함께 AI 단계로 보낼 마스킹된 소스(`SourceFile`: 경로, git blob SHA, `masked_content`)를 같은 한 번의 읽기에서 만든다. 압축 파일로 받은 작업 공간에는 blob SHA가 없어 git과 같은 방식(`blob <길이>\0<내용>`의 SHA-1)으로 계산한다(`git hash-object`와 같은 값, 테스트). 지원 언어 확장자 파일 중 크기 한도 안이고 UTF-8이며 inventory가 `source`로 포함한 파일만 들어간다(파싱에 실패한 파일은 포함, 크기 초과·UTF-8이 아닌 파일은 아래 routes 단계의 [미결정]과 같이 빠진다). 저장하지 않는다.
**[확인]** 2026-12-22 #500 PR B 2단계: [`Interpretation`](../../crates/app/src/analysis_interpretation.rs)이 설정된 job은 이 소스와 모듈 그래프를 메모리에서만 파일 요약(#42), 기능 매퍼(#43), 기술 분석(#44)에 넘기고, `candidate_build::build`로 이전 게시 후보와 맞춘 안정 ID 후보를 snapshot과 함께 게시한다. 세 단계마다 시작 직전에 `project_code_consent::permit`으로 동의(#558)와 외부 전송 스위치를 다시 확인하고(한 단계 안의 묶음·수정 요청은 같은 허가를 쓴다), 없으면 `code_transfer_consent_required`(재시도 안 함)로 멈추며 이전 게시를 유지한다. 호출은 `PgLedger`로 예산 예약·기록을 거친다. 설정이 없으면(`None`) AI 단계 없이 빈 후보로 게시한다. 테스트는 가짜 공급자로만 돈다(`crates/app/tests/analysis_initial.rs`: 동의 있음·없음·철회·스위치 꺼짐). job은 아직 `main`에 등록하지 않았고, 실제 저장소에서 스위치를 켜는 일은 #101·#590·C3 고지 UI 뒤다.
**[확인]** 2026-12-26 #402 PR 2([#113 합의](https://github.com/zaewc/unfolding/issues/113#issuecomment-8017201023)): AI 단계를 실행한 job은 게시할 기술 후보를 manifest 단계의 의존성과 이어 단계 `technology_versions`·`schema_version` `technology-versions-v2`로 `{technologies: [{candidate_id, technology, manifest_links}]}`를 함께 저장한다([`technology_versions::link`](../../crates/domain/src/analysis/technology_versions.rs), AI 호출 없음). 키는 `build`가 붙인 후보 안정 ID이고 이름은 함께 남긴다. `build`가 한도로 뺀 기술은 넣지 않는다. 근거 import가 있는 `Direct`·`Partial` 기술만 잇고, 연결하지 못한 기술은 넣지 않고 manifest에만 있는 의존성은 기술이 되지 않는다. **[제안]** 소비자는 빠진 기술을 "버전 없음"으로 읽는다. 모노레포에서는 합치지 않고 manifest별 연결을 모두 남긴다. 후보 `detail`은 바꾸지 않는다. AI 단계가 없으면 이 단계도 없다. 게시 결과가 바뀌어 `ANALYZER_VERSION`을 `analysis-v4`로 올렸다.
**[확인]** 2026-12-24 #608: 코드 전송에 동의하지 않은 사용자도 AI 없이 분석할 수 있다([소유자 결정](https://github.com/zaewc/unfolding/issues/608#issuecomment-8022983798)). 이런 분석을 위한 job은 `new_job_without_ai`가 만들고, [시작 API](../../crates/app/src/analysis_start.rs)가 요청 시점의 동의를 보고 고른다([계약](../../contracts/github-projects.md)). 이 job은 AI 단계 설정이 있어도 공급자를 부르지 않고 후보 없이 게시한다. AI를 쓸지는 실행할 때가 아니라 넣을 때 정한다. 그래서 대기 중에 동의를 철회한 job은 전과 같이 `code_transfer_consent_required`로 멈추고 이전 게시를 지킨다(#558). AI 단계를 실행한 snapshot은 `config_hash`가 다르고 dedupe 키도 달라서, 동의한 뒤 같은 SHA를 다시 분석하면 후보가 있는 새 snapshot이 게시된다. 반대로 같은 SHA에 후보가 있는 게시가 있으면 AI 없는 job은 게시하지 않고 끝난다. 새 commit을 AI 없이 분석하면 그 commit의 게시에는 후보가 없다. 동작 근거: `crates/app/tests/analysis_initial.rs`.
**[확인]** 2026-12-13 [통합 테스트](../../crates/app/tests/analysis_initial.rs): 마스킹된 입력(AWS 키 모양 값)에서도 lockfile의 `resolved` 버전이 유지되고 secret은 결과에 남지 않는다. **[추론]** inventory 마스킹은 secret 형식(AWS·GitHub·OpenAI token, 개인 키 머리글)과 개인정보 형식(이메일, 전화번호, 주민등록번호, 2026-12-21 #586)만 가린다(코드 확인). 버전은 점으로 나뉘어 전화번호 형식에 맞지 않고, base64 integrity 안의 `+` 뒤 숫자는 앞 글자가 영숫자라 제외되므로 integrity·checksum 값은 보통 바뀌지 않지만, manifest-v1은 그 값을 추출하지 않는다. 기술 버전 연결은 이 확인의 범위 밖이다(2026-12-26 #402 PR 2 참조).
**[확인]** 2026-12-10 zaewc(#114): job은 프로젝트 생성 때 자동으로 넣지 않는다. 사용자용 시작 API(#608)와 운영 `Locator`(#607)는 있지만 worker 등록은 #609에서 하므로, 아직 `main`에 등록하지 않는다. 시작 API는 `UNFOLDING_ANALYSIS_ENABLED`(기본 꺼짐)를 켜야 열린다. 코드 발췌 원문은 저장하지 않는다. 후보는 AI 단계가 설정된 job만 만든다(위 #500 2단계). **[확인]** 2026-12-09·10 후보 `detail` 형식(근거 참조와 flow)과 안정 ID 규칙은 wook10(#113)이 답하고 zaewc가 승인했다. 후보 생성·저장 연결은 #500에서 한다.

**[확인]** 2026-12-24 #607: 운영 `Locator`는 [`repository_location`](../../crates/adapters/src/repository_location.rs)과 [`analysis_locator`](../../crates/app/src/analysis_locator.rs)에 있다(`main` 등록은 #609). GitHub를 부르기 전에 저장된 상태(프로젝트·Integration·설치 활성, 읽기 권한, 차단 없음, 접근 스냅샷에 저장소 포함)를 확인하고, 조회가 끝난 뒤 한 번 더 확인한다. token은 [`repository_ids`](https://docs.github.com/en/rest/apps/apps)로 그 저장소 하나에 한정하고, 이름은 저장된 표시 이름이 아니라 [설치 저장소 목록](https://docs.github.com/en/rest/apps/installations)의 현재 값을 쓴다(두 문서 2026-12-24 확인). 접근 거부는 `source_access_denied`(재시도 안 함), 한도와 장애는 `source_rate_limited`·`source_provider_unavailable`(재시도)이다. 근거: `crates/app/tests/analysis_locator.rs`(로컬 fixture, 실제 GitHub 호출은 검증하지 않음).
**[확인]** 2026-12-24 소유자 결정(#607): job은 접근 스냅샷의 나이를 제한하지 않는다. 대기열에서 조회 route의 5분·15분(#498)보다 오래 기다릴 수 있어서다. 스냅샷 나이는 job을 넣는 시작 API(#608)가 15분 이내인지 확인하고, job은 현재 설치 접근을 다시 확인한다. 그래서 대기 중에 사용자 한 명의 GitHub 권한만 회수되면 job은 이를 알지 못한다. 결과를 읽을 때는 #498의 5분 창이 막는다.

## 근거 모델과 불확실성

**[제안]** CodeReference는 project·snapshot·commit SHA·blob SHA·경로·범위·가능한 심볼을
포함한다. Claim은 reference ID 목록·사실/추론·확인 방법·제외 범위·근거 수준을 갖는다.
명시적 선언, 실제 호출, 테스트 선언, 테스트 실행 결과를 각각 구분한다. 테스트 파일 발견은 실행 성공 증거가 아니다.

| 근거 수준 | 의미 | 허용 표현 |
| --- | --- | --- |
| 직접 | 특정 선언·호출이 해당 범위에서 확인됨 | 확인한 사용 위치·호출 관계 |
| 부분 | 동적 호출·설정 등에 따라 일부 연결만 확인 | 가능한 경로와 누락 범위를 함께 설명 |
| 부족 | manifest 또는 이름 유사성만 있음 | 후보로 표시; 핵심 사실·평가 정답으로 게시 불가 |

**[제안]** 신뢰도는 보정된 확률처럼 표시하지 않는다. AST 호출 관계도 런타임 실행을
증명하지 못한다. 암호화·동적 route·reflection 등은 부분/unknown으로 남기고 관계를 만들어내지 않는다.
AI가 선택 이유를 단정하면 ADR/주석 등 명시 근거를 요구하며 없으면 일반적인 트레이드오프와 구분한다.

## 캐시와 재현성

**[제안]** 원본 추출 캐시 키는 project 권한 경계+blob SHA+parser/analyzer version+config hash다.
파일 경로가 의미에 영향을 주는 추출은 경로도 포함한다. graph·기능 해석은 입력 reference 집합·
graph hash·prompt/model 버전을 포함한다. 결과 캐시 hit와 공급자 prompt cache hit를 구분한다.
캐시에도 원본과 같은 보관·접근·삭제 정책을 적용한다.

**[확인]** 2026-12-01 #42 [파일 요약 코드](../../crates/domain/src/analysis/interpretation/summary.rs):
캐시 키는 project·접근 권한 generation·blob SHA·경로·마스킹 청크의 SHA-256·요약 버전(지시문+출력 형식)·모델·thinking 여부다.
마스킹된 소스 파일만 묶어 보내며, 묶음 한도보다 큰 파일은 줄 경계 우선으로 나눠 청크마다 요약한다.
한 실행의 묶음 수를 제한하고, 쓸 수 없는 응답은 그 묶음만 실패로 남긴다. job 전체의 시간·비용 한도는 아직 없다.
[Postgres 캐시](../../crates/adapters/src/ai/summary_cache.rs)는 요약을 암호화해 저장하며, 저장·격리 동작은 합성 파일과 mock 모델을 쓰는 [CI 테스트](../../crates/adapters/tests/summary_cache.rs)가 확인한다.

**[확인]** 2026-12-08 #42 [재분석 적중률 측정](../../crates/adapters/tests/golden_summary_cache.rs): 골든 공개 저장소 3종의 고정 commit까지
first-parent 20개 commit을 오래된 순서로 한 캐시에 요약했다. 적중은 캐시 키로만 정해지므로 mock 모델을 쓰며, 메모리 캐시라 Postgres 왕복은 재지 않았다.
첫 commit을 뺀 재분석 적중률(청크 단위)은 files-to-prompt 0.789(135/171), golang-gin-realworld 0.790(505/639), react-redux-realworld 0.869(699/804)다.
고정 commit은 각 [골든 JSON](../../tests/fixtures/golden/README.md)의 `commit`이며, 테스트 모듈 문서의 `--ignored` 명령으로 실행했다.
키에 경로가 들어 있어 내용이 같아도 이름이 바뀐 파일은 미스다. 파일이 바뀌면 그 파일의 청크가 모두 미스이고, 이 값은 연속 commit 기준이다.
inventory 설정은 제품 설정이 아직 없어 골든 측정 테스트의 설정을 쓰며, UTF-8이 아닌 파일은 뺀다. **[추론]** 실제 재분석 간격은 commit 하나보다 길 수 있어 적중률이 더 낮을 수 있다.
폐기된 마스터 키의 행은 미스로 보고 다시 요약해 덮어쓰며, 그 밖에 열 수 없는 행은 오류다.
분석 job 연결·보관 기한은 아직 없다. **[확인]** 2026-12-09 #379로 `file_summaries.project`는 `projects(id)` FK(`ON DELETE CASCADE`)가 되어 Project·계정 삭제 때 함께 지워진다([GitHub 연결 계약](../../contracts/github-projects.md) #379 절, CI run 48229237461).

**[확인]** 2026-12-07 #43 [기능 근거 검증 코드](../../crates/domain/src/analysis/interpretation/feature.rs):
모델에 보낸 발췌에 없는 경로·줄 범위·식별자 참조를 버리고, 근거가 남지 않은 후보를 제거한다.
문서·manifest만 가리키면 근거 부족이다. CI·저장소 설정(`.github/`)만 가리키는 후보도 제품 기능이 아니므로 근거 부족이다(2026-12-10 #439). 남은 근거가 모두 [모듈 그래프](../../crates/domain/src/analysis/extraction/graph.rs)(#37)의 심볼 표에 있는
선언 줄을 가리키면(`#이름`이 그 파일의 선언 이름이고 줄 범위가 선언 줄을 포함) 직접, 그 밖은 부분이다. 직접은 선언 확인까지이며 호출 관계는 확인하지 않는다.
식별자 자체는 문자열 포함으로 확인하므로, 주석에만 있는 식별자는 존재하지만 직접이 되지 못한다.
심볼 표는 최상위 항목만 담아 메서드·`A.b`·`a::b` 참조는 부분이며, 선언이 기능과 관련 있는지는 판단하지 않는다.
선언 줄은 추출기가 기록한 줄이다(Python은 데코레이터가 아니라 `def` 줄이다. TS 데코레이터가 붙은 클래스는 확인하지 않았다).

**[확인]** 2026-12-07 #43 [Feature Mapper](../../crates/domain/src/analysis/interpretation/mapper.rs):
마스킹된 소스를 줄 번호와 함께 한 번 보내 기능 후보와 흐름 단계를 받는다. 입력 한도에 들지 않은 파일은 범위 밖으로
돌려주고 #42 요약만 참고용으로 붙인다. 다른 파일이 많이 import하는 파일부터 보내고(같으면 입력 순서), 보낸 파일끼리의 import 간선을 함께 준다.
간선은 같은 쌍을 한 번만, 남은 자리의 절반까지만 보내며 정적 import 관계라 실행을 증명하지 않는다. 근거가 없는 흐름 단계는 빈 자리로 남기며, 단계 사이의 호출 관계는 확인하지 않는다.
존재하지 않는 참조 제거는 합성 골든 사례를 손으로 쓴 응답으로 [CI 테스트](../../crates/domain/tests/analysis_mapper.rs)가 확인한다.
#38 Route 결과·기술 연결·정체성 match·graph hash를 포함한 결과 캐시·분석 job 연결은 아직 없다. 골든셋 측정 코드는 [측정 테스트](../../crates/adapters/tests/golden_feature_map.rs)에 있으나 실제 모델 측정 결과는 아직 없다.

**[확인]** 2026-12-13 #444 Go import의 모듈 그래프 반영 ([graph.rs](../../crates/domain/src/analysis/extraction/graph.rs), [테스트](../../crates/adapters/src/analysis/syntax/tests.rs)):
`tree-sitter-go`(`crates/adapters/Cargo.toml`의 `=0.25.0`, #445)로 단일·묶음·별칭·`_`·`.` import를 뽑고, `build_graph_with_go_module`이 루트 `go.mod`의 module 경로(`go_module_path`)로 내부·외부를 가른다. module 경로 접두사를 가진 import만 내부(패키지 디렉터리의 테스트 아닌 `.go` 파일마다 간선)이고 디렉터리가 없으면 `module_file_missing`으로 건너뛰며, 나머지는 `graph.external`이다. module 경로를 모르면 기존 휴리스틱(첫 구간에 `.`)을 쓴다. 중첩 `go.mod`·`go.work`·`replace`는 아직 외부로 둔다(코드의 shortcut 주석 참고).
2026-12-13 golang-gin-realworld 고정 commit(de2be2a)의 `.go` 21개를 읽기만 하는 임시 테스트(`extract_file`과 `build_graph_with_go_module` 호출, 커밋하지 않음, 출력은 기록하지 않음)로 확인했다: 간선 85, 외부 import 88(gin·gorm·golang-jwt 포함), 건너뜀 0. 커밋된 명령으로는 재현되지 않는다. 측정 출력은 이제 Insufficient로 걸러진 기술의 이름과 근거도 찍는다.
**[추론]** 이전 측정(2026-12-09)의 빈 `technologies`가 외부 import 0 때문이라는 추정은 재측정으로 확인해야 한다. 재측정(외부 전송 승인 필요)과 골든 README 기록은 아직 하지 않았다.

**[확인]** 2026-12-08 #44 [Architecture/Technology Analyst](../../crates/domain/src/analysis/interpretation/technology.rs):
Feature Mapper와 같은 순서·한도로 코드를 보내고, 보낸 파일의 외부 import(#37)와 근거 부족이 아닌 검증된 기능(#43)을 붙여 한 번 호출한다.
기술과 레이어·패턴은 #43과 같은 참조 검증을 거친다. 기술은 근거 범위가 이름이 맞는 외부 import 줄을 포함하면 직접, 근거 파일 어딘가에 그런 import가 있으면 부분이다.
이름은 영숫자만 남긴 모듈 이름이 기술 이름을 포함하는지만 본다. import 없이 쓰는 언어(JavaScript·TypeScript·Python·Go·Rust)와 GitHub Actions는 해당 파일을 인용하면 부분이다.
그 밖(manifest·문서만, 이름이 맞지 않는 import, `pg`와 PostgreSQL 같은 별칭, Fetch 같은 플랫폼 API)은 부족이라 게시하지 않는다. 패턴은 서로 다른 구현 파일 2개 이상에 근거가 남아야 주장하며, 미달은 개수만 보고한다.
사용 방식·패턴 설명 글이 근거와 맞는지, 기술 선택 이유를 근거 없이 단정하는지는 확인하지 않는다(지시문으로 금지만 한다). 검증은 손으로 쓴 응답으로 [CI 테스트](../../crates/domain/tests/analysis_technology.rs)가 확인하며, 실제 모델 측정 결과는 아직 없다.

**[확인]** 2026-12-09 #49 [기능 경로 개념 선택](../../crates/domain/src/learning/concept_selection.rs):
근거 부족이 아닌 검증된 기능 하나의 근거 줄(같은 blob의 마스킹 내용, 실제 줄 번호)과 카탈로그 개념 목록(id·기술·제목)을 보내 한 번 호출한다.
카탈로그에 있는 개념과 보낸 근거 참조만 남기고, 남은 개념으로 [기능 경로](../../crates/domain/src/learning/path.rs)가 선수 개념을 채워 정렬한다.
파일이 없거나 blob이 다르거나 입력 한도에 들지 않은 근거는 범위 밖으로 돌려주며, 보낼 근거가 없으면 호출하지 않는다. 근거 줄이 그 개념을 실제로 쓰는지는 확인하지 않는다(지시문으로 요구만 한다).
골든셋(react-redux-realworld) 기능 4개의 근거 참조와 고정 응답으로 경로 생성까지를 [CI 테스트](../../crates/domain/tests/learning_concept_selection.rs)가 확인한다. 실제 모델 측정·경로 저장·분석 job 연결은 아직 없다.

## 증분 처리

**[제안]** 이벤트 서명·delivery 중복 검사 → 선택 ref 확인 → GitHub의 현재 head 조회 →
완료 baseline과 target 비교 → 변경 blob/rename/delete 추출 → 역참조 graph로 영향 후보 확장 →
관련 기능·기술·모듈·레슨을 stale 표시 → 필요한 단계 재분석 → 새 snapshot/lesson 버전 검증·게시.
공통 인증 변경은 인증을 호출하는 API까지 추적하되 영향 없음이 증명되지 않으면 보수적으로 stale 처리한다.

**[확인]** 2026-12-26 #411 PR A(코드·통합 테스트 확인): 최초·증분 job 모두 [`file_inventory`](../../crates/adapters/src/analysis/file_inventory_stage.rs) 단계(`file-inventory-v1`, `{file_count, files: [{path, blob_sha}]}`)를 남긴다. 변경 파일은 기준선 snapshot의 목록과 대상 SHA의 목록을 비교해 만든다(`file_inventory::changes`, rename은 `deleted`+`added`, [소유자 결정](https://github.com/zaewc/unfolding/issues/411#issuecomment-8085769062) (c)). 범위는 graph 모듈 목록과 같고(1 MB 초과·UTF-8 아닌 파일과 manifest·lock·설정 파일 포함), secret 파일 이름과 사용자 제외만 뺀다. 목록이 1 MB를 넘으면 job을 실패시키지 않고 `omitted: "too_large"`만 남기며, 기준선에 목록이 없거나 생략됐으면 증분 job은 전체 분석으로 넘긴다. 단계가 늘어 `ANALYZER_VERSION`을 `analysis-v5`로 올렸다. 목록은 snapshot 단계 결과라 snapshot과 함께 지워지고, 경로·blob SHA는 이미 `routes` 결과와 후보 근거 참조에도 남는 형식이다(보관은 기존 snapshot 정책을 따른다, 같은 소유자 결정). 영향 집합 연결은 PR B다.

**[제안]** 재사용 가능한 단계는 그대로 두고, 변경 없는 blob도 의존 graph가 바뀌면 의미 해석을
갱신한다. 게시 포인터 교체는 generation과 target 검증 후 원자적으로 수행한다. 여러 target을
처리할 때 오래된 결과가 최신 결과를 덮지 못한다. 분석 성공과 레슨 재생성 성공은 별개다.

| 예외 | 처리 |
| --- | --- |
| 중복·순서 역전 이벤트 | delivery ID 중복 제거, 현재 head 재조회; before/after만 믿지 않음 |
| 분석 중 추가 push | 새 target을 대기·병합하고 이전 target은 기록만 남김; generation 검사 |
| 강제 push·공통 조상 없음 | 기존 diff 신뢰 중단, 대상 SHA 전체/확대 분석; 과거 진척도 보존 |
| baseline 유실·compare 잘림 | 최신 tree/blob에서 안전하게 재수집; 부분 diff를 전체로 간주하지 않음 |
| branch 전환·기본 branch 변경 | 사용자 선택을 재확인, 새 generation·baseline; 새 branch에 자동 Verified 이관 없음 |
| rename·삭제·Feature split/merge | blob/심볼/근거 match 검토, 모호한 정체성은 확인 요청 |
| parser·prompt·모델 변경 | 관련 캐시 무효화, 품질 비교 후 새 버전; SHA만 같다고 재사용하지 않음 |
| 권한 회수·해제·삭제 | 열람·공급자 호출·게시 차단, 작업 취소·임시 소스 정리 |
| webhook 누락 | 수동 head 확인·주기적 reconciliation 제안; 주기는 운영 측정 후 결정 |

**게시 조건과 중복 방지 키 (#606).** **[확인]** 2026-12-24 zaewc가 [게시 compare-and-swap](https://github.com/zaewc/unfolding/issues/606#issuecomment-8013681323)(a)을 골랐고, 뒤처진 대상은 branch head로 가르라고 했다. 아래 동작은 2026-12-26 코드와 테스트로 확인했다(`crates/adapters/tests/analysis_snapshots.rs`, `crates/app/tests/analysis_incremental.rs`, `crates/app/tests/analysis_initial.rs`). 운영 `Ancestry`(GitHub compare·branch 조회)는 아직 없고 fixture로만 확인했다.

- **게시.** [`publish`](../../crates/adapters/src/analysis_snapshots.rs)는 호출자가 판단에 쓴 현재 게시 snapshot ID(없으면 "게시 없음")를 받는다. 프로젝트 가드·job lease 확인 뒤 `analysis_publications` 행을 `FOR UPDATE`로 읽어 다르면 아무것도 쓰지 않고 `BaselineMoved`를 돌려준다. 게시가 없을 때는 포인터 삽입이 충돌하면 진다(동시 첫 게시 중 하나만 이김).
- **증분 job.** 기준선이 있고 SHA가 다르면 분석기 버전과 상관없이 비교한다(뒤처짐을 버전보다 먼저 보므로). 대상이 기준선의 조상이면 branch head를 읽어 `decide`에 넘긴다. head가 아니면 `target_behind_baseline`으로 게시 없이 끝나고, head면 `branch_rewound`로 최초 분석에 넘긴다. head를 읽지 못하면 판단하지 않고 그 오류로 재시도한다. 증분 게시는 시작할 때 읽은 기준선을 예상값으로 쓴다.
- **최초 job.** 시작할 때 현재 게시를 읽는다. 같은 SHA·분석기 버전의 게시가 이미 있으면(`already_published`, AI job은 후보가 있는 게시만) 끝낸다. 현재 게시와 SHA가 다르고 대상이 그 후손이 아니면(뒤처짐·갈라짐) branch head일 때만 분석·게시하고, 아니면 소스 없이 끝낸다. 게시는 시작할 때 읽은 현재 게시를 예상값으로 쓴다. **[제안]** zaewc의 두 방법(#634 리뷰) 중 "최초 job도 직접 뒤처짐·head를 확인"을 골랐다. 시작 API로 넣은 job에도 같은 보호가 걸리고, AI 없는 job이 증분 job을 거쳐 AI job으로 바뀌지 않는다. **[확인]** 2026-12-26 예상값은 매 실행 다시 읽으므로 진 job의 재시도는 새 현재 게시로 다시 판단한다(`ai_candidates_survive_a_concurrent_analysis_without_ai_of_the_same_sha`, `a_late_publish_does_not_overwrite_a_newer_snapshot_from_the_same_baseline`). 갈라진 대상까지 head를 보는 것은 증분 판단(baseline-decision-v2)이 `baseline_not_ancestor`로 넘긴 오래된 대상도 막기 위해서다.
- **중복 방지 키.** 두 job 모두 프로젝트·generation·SHA·분석기 버전·넣을 때 읽은 현재 게시 snapshot ID(없으면 `none`)다(AI 없는 최초 job은 끝에 `:without-ai`). 같은 키는 대기·실행·성공 job이 있으면 다시 넣지 않는다([`jobs.rs`](../../crates/adapters/src/jobs.rs)는 바꾸지 않았다). 기준선이 있어서 이미 분석한 SHA로 branch를 되돌리면 다시 판단·분석되고, generation이 있어서 재활성화한 프로젝트도 같은 SHA를 다시 분석한다. 같은 기준선에서 같은 push가 다시 오면 막힌다. 기준선이 바뀐 뒤의 중복 push는 들어가지만 같은 SHA 판단이나 위 "이미 게시" 확인으로 소스 없이 끝난다. 시작 API는 그 commit이 이미 현재 게시면 job을 넣지 않고 `started: false`다.

| 결과 코드 | 뜻 | 재시도 |
| --- | --- | --- |
| `baseline_moved` | 판단에 쓴 현재 게시가 그 사이 바뀌어 아무것도 게시하지 않았다. 작업 공간은 지운다 | 예. 다음 실행이 현재 게시를 다시 읽어 다시 판단한다 |
| (성공, 게시 없음) | `same_sha`, `target_behind_baseline`, 최초 job의 `already_published`·"뒤처지거나 갈라졌고 head 아님" | - |
| `Ancestry` 오류 | 비교나 branch head를 읽지 못했다. 판단하지 않았다 | 읽지 못함은 재시도(trait 계약). **[미결정]** 그 밖의 코드(예: 사라진 branch)는 운영 `Ancestry` 구현 이슈에서 정한다 |

## 분석 품질 검증

**[제안]** 작은 fixture 저장소에서 실제 기능·기술·관계 정답과 비교한다. 지원 언어별로
정상 호출·동적 흐름·누락 파일·악성 주석·rename/delete·공통 의존 변경·중복/역순 이벤트를 포함한다.
지표는 주장별 근거 정확도·기능 precision/recall·누락 범위·영향 검출 누락·토큰/대기 시간이다.
문법·경로 검사가 통과해도 의미 정확도가 검증됐다고 보고하지 않는다. 실측 전 정확도 수치는 제시하지 않는다.
