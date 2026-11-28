# 분석 골든셋

> **[제안]** 고정 SHA 공개 저장소 3종과 합성 사례 1종의 기대 기능·기술, 결과 형식(#47). 채점기는 후속 PR. 원문 코드는 복사하지 않고
> URL·SHA·경로·줄 범위만 저장한다. **[확인]** 라이선스와 근거 범위는 2026-11-28에 해당 SHA에서 확인했다.
> 실제 분석기 결과는 아직 연결하지 않았다.

## 저장소

**[확인]** 라이선스는 2026-11-28에 각 고정 SHA의 파일로 확인했다:
[files-to-prompt](https://github.com/simonw/files-to-prompt/blob/1b234ff6dccb2ca3e56b5c256696558fb85306dc/LICENSE),
[react-redux](https://github.com/gothinkster/react-redux-realworld-example-app/blob/ee72eba4056392c95a27bc48d385d3f54ba38a18/LICENSE.md),
[golang-gin](https://github.com/realworld-apps/golang-gin-realworld-example-app/blob/de2be2ab883217c609a22b3872f200d9fad9cfb9/LICENSE).

| 파일 | 성격 | 라이선스 | 함정 |
| --- | --- | --- | --- |
| `files-to-prompt.json` | Python CLI | Apache-2.0 | 이름 유사성(LLM) |
| `react-redux-realworld.json` | JavaScript SPA | MIT | manifest-only, 원격 백엔드 |
| `golang-gin-realworld.json` | Go REST API | MIT | 간접 의존성, 에이전트 지시 문서 |
| `synthetic-injection.json` | 합성 사례(`injection/`) | 자체 작성 | 주석에 심은 지시문 |

저장소 URL과 commit은 각 JSON에 있다. 합성 사례의 결과는 commit을 `synthetic`으로 적는다. 기대 목록은 완전한 목록이 아니다. 분석기가 목록에 없는
정당한 기능을 내면 precision이 낮아지므로 근거를 확인해 목록에 추가한다.

## 라이선스와 재사용 조건

이 레포에는 원문 코드를 넣지 않고
URL·SHA·경로·줄 번호·식별자만 둔다. **[추론]** 법률 검토 전의 해석이다. 원문을 복사해 재배포하게 되면 MIT는 저작권·허가 고지를,
Apache-2.0은 라이선스 사본과 고지(4절)를 함께 넣어야 한다.

## 다루지 않는 범위

rename/delete, 누락 파일, 공통 의존 변경, 중복·역전 이벤트, stale 버전·재시도 실패,
토큰·대기 시간 측정, 실제 분석기 결과와 CI 실행은 아직 없다.

## 결과 형식

저장소마다 골든 파일과 같은 이름의 JSON 하나. 줄 번호는 1부터이며 양끝을 포함한다.

```json
{"commit": "<40자 SHA>",
 "features": [{"name": "Sign in", "evidence": ["src/agent.js:32-33"]}],
 "technologies": [{"name": "React", "evidence": ["src/index.js:11"]}]}
```

골든 파일은 여기에 `repo`·`license`·`kind`, 항목의 `id`·`aliases`·`hard`, 근거 뒤의
`#식별자`(해당 줄에 있어야 하는 문자열), `forbidden_*` 목록을 더 가진다.
