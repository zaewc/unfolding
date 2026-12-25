//! 학습 도메인: 개념 카탈로그와 선수 관계, 기능 경로의 AI 개념 선택, 기능·기술 경로,
//! 경로 간 진척 공유, 공용 개념 설명, 프로젝트 결합 레슨, 진행 상태와 개념 숙련도, 문항 채점,
//! 서술 답안 AI 채점과 그 품질, 복습 스케줄, 보상 원장, 레슨 stale 판정과 재생성 순서.

pub mod ai_grading;
pub mod assessment;
pub mod catalog;
pub mod concept_selection;
pub mod explanation;
pub mod grading_quality;
pub mod lesson;
pub mod mastery;
pub mod path;
pub mod progress;
pub mod review;
pub mod reward;
pub mod stale;
