// Dashboard-only view data for the #198/#240 prototype, keyed by the entities/knowledge-graph IDs. Not repository data.
import type { EvidenceLevel } from "@/entities/knowledge-graph";

export const currentLesson = {
  lessonId: "l-transaction",
  moduleId: "m-transaction",
  status: "학습 중" as const,
  step: "Understand — 주문 저장 코드 읽기",
  minutes: 6,
};

export const recommendation = {
  lessonId: "l-session",
  moduleId: "m-session",
  reason:
    "로그인 기능의 핵심 개념이며 선수 지식이 없어 바로 시작할 수 있습니다.",
  minutes: 5,
};

export const discoveries = [
  {
    nodeId: "t-stripe",
    text: "결제 기능이 Stripe로 카드 결제를 요청합니다.",
    path: "src/checkout/pay.ts",
    evidence: "inferred" as EvidenceLevel,
  },
  {
    nodeId: "m-transaction",
    text: "주문 저장과 재고 차감이 같은 트랜잭션 안에서 실행됩니다.",
    path: "src/orders/create.ts",
    evidence: "confirmed" as EvidenceLevel,
  },
  {
    nodeId: "t-react",
    text: "React는 설치되어 있지만 결제 화면에서 쓰는지는 확인하지 못했습니다.",
    path: "package.json",
    evidence: "unverified" as EvidenceLevel,
  },
];

export const changeNotice = {
  text: "src/orders/create.ts가 바뀌어 「트랜잭션」 레슨 1개에 영향이 있을 수 있습니다.",
};

// ponytail: no module is due for review in this fixture; the page shows that empty case.
export const reviewDue: { moduleId: string; text: string } | null = null;
