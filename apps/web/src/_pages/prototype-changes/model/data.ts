// Change-log view data for the #198/#240 prototype, keyed by the entities/knowledge-graph IDs. Not repository data.
// Static: no invalidation logic here (#62/#63 own that).
import type { EvidenceLevel } from "@/entities/knowledge-graph";

export type RefreshStatus = "refreshed" | "regen-pending" | "needs_review";
export type ChangeSection = "new-tech" | "new-feature" | "changed-feature" | "affected-lesson" | "reanalysis";

export interface ChangeItem {
  section: ChangeSection;
  targetId: string; // node ID, or lesson ID for affected-lesson
  moduleId?: string;
  what: string;
  why: string;
  path: string;
  evidence: EvidenceLevel;
  status: RefreshStatus;
}

export const changes: ChangeItem[] = [
  { section: "new-tech", targetId: "t-stripe", what: "결제 SDK 의존성과 결제 요청 코드가 새로 생겼습니다.", why: "package.json에 stripe가 추가됐고 결제 요청 함수가 SDK를 호출합니다.", path: "src/checkout/pay.ts", evidence: "inferred", status: "refreshed" },
  { section: "new-feature", targetId: "f-checkout", what: "장바구니 주문을 결제하고 확정하는 흐름이 새로 생겼습니다.", why: "/checkout 경로와 주문 생성 함수가 새로 추가됐습니다. 기능 이름은 추론이라 확인이 필요합니다.", path: "src/orders/create.ts", evidence: "inferred", status: "needs_review" },
  { section: "changed-feature", targetId: "f-login", what: "세션 저장 위치가 메모리에서 PostgreSQL로 바뀌었습니다.", why: "세션 생성 함수가 메모리 Map 대신 sessions 테이블에 씁니다.", path: "src/auth/session.ts", evidence: "confirmed", status: "refreshed" },
  { section: "affected-lesson", targetId: "l-session", moduleId: "m-session", what: "레슨의 코드 예시가 이전 SHA의 메모리 저장 코드를 가리킵니다.", why: "레슨이 근거로 쓰는 src/auth/session.ts가 바뀌었습니다.", path: "src/auth/session.ts", evidence: "confirmed", status: "regen-pending" },
  { section: "affected-lesson", targetId: "l-transaction", moduleId: "m-transaction", what: "새 결제 기능의 주문 저장 코드로 레슨이 새로 생성됐습니다.", why: "주문 저장과 재고 차감이 같은 트랜잭션 안에서 실행됩니다.", path: "src/orders/create.ts", evidence: "confirmed", status: "refreshed" },
  { section: "reanalysis", targetId: "m-webhook", what: "결제 결과 webhook 처리 경로를 다시 분석해야 합니다.", why: "handler가 런타임에 등록돼 호출 경로를 정적으로 확인하지 못했습니다.", path: "src/payments/webhook.ts", evidence: "unverified", status: "needs_review" },
  { section: "reanalysis", targetId: "t-postgres", what: "공통 DB 연결 설정이 바뀌어 사용 위치를 다시 확인합니다.", why: "공통 의존 변경은 영향 없음이 증명되지 않으면 보수적으로 다시 분석합니다.", path: "src/db/pool.ts", evidence: "inferred", status: "regen-pending" },
];
