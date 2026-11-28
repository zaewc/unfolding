# Documents

One line per document. Read this index first, then open only what the task needs.
Roadmap, priorities and open decisions live in GitHub milestones and issues, not here.

Claim markers used in every document: **[확인]** verified (source, date) ·
**[제안]** proposal · **[추론]** inference · **[미결정]** open decision.

| Document | What it answers |
| --- | --- |
| [제품 요구사항](product/prd.md) | 대상 사용자, 핵심 루프, MVP 수락 기준, 지표와 승인 대기 항목 |
| [사용자 플로우](product/user-flows.md) | 가입·분석·학습·평가·변경 반영의 정상 경로와 실패·복구 상태 |
| [시스템 개요](architecture/system-overview.md) | 모듈·프로세스 경계, 기술 선택, 작업 계약과 오류·관측성 |
| [도메인 모델](architecture/domain-model.md) | 엔티티 관계, 스냅샷·레슨 버전, 기능 정체성과 진척도 불변 조건 |
| [저장소·증분 분석](architecture/repository-analysis.md) | 추출·AI 해석·근거 검증, 캐시와 변경 영향·예외 처리 |
| [AI 아키텍처·비용](architecture/ai-architecture.md) | JEB 확인 범위, 역할 계약, 출력 검증·계정별 큐·예산과 용량 가정 |
| [보안·개인정보](architecture/security-and-privacy.md) | GitHub 권한, 코드 전송·격리, 비신뢰 입력과 보관·삭제 통제 |
| [디자인 원칙](design/design-principles.md) | 주석 달린 원고 방향, 시각 계약, 외부 Skill 조사와 Anti-slop 검수 |
| [정보 구조·화면 명세](design/information-architecture.md) | 화면별 정보·행동·상태, 두 학습 경로와 반응형·접근성 수락 기준 |
| [제품 디자인 Skill](../.claude/skills/unfolding-product-design/SKILL.md) | 제품 UI·플로우·카피의 작업 절차와 조건별 검수표 |
| [아키텍처 Skill](../.claude/skills/unfolding-architecture/SKILL.md) | 모듈·데이터·API·작업 변경의 경계·격리·불변 조건 검토 |
| [AI 분석 Skill](../.claude/skills/unfolding-ai-analysis/SKILL.md) | 프롬프트 계약·근거·공급자 호출·비용·주입 방어의 작업 절차 |
| [M0 교차 검토](planning-review.md) | 요구사항 추적, 설계 불일치 수정, 남은 결정과 검증 범위 |
| [분석 골든셋](../tests/fixtures/golden/README.md) | 고정 SHA 저장소의 기대 기능·기술, 결과 형식과 채점 기준 |
| [AI 카세트 리플레이](../tests/fixtures/ai-cassettes/README.md) | 카세트 키·재녹화 조건·주입 canary와 현재 미구현 범위 |
| [개발 환경](development.md) | 고정 툴체인·빈 앱 구조와 로컬 실행·검증 범위 |
| [API 계약 위치](../contracts/README.md) | 이후 API 계약·타입 생성 경계와 현재 미구현 범위 |
