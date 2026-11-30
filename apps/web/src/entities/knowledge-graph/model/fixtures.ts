// Synthetic fixture for the #198/#240 prototype. Not repository data.
// Names and IDs are the shared fixture contract for every prototype screen.

export type EvidenceLevel = "confirmed" | "inferred" | "unverified";
export type NodeKind = "feature" | "technology" | "module";

export interface ProtoProject {
  id: "p-demo";
  name: "demo-shop";
  branch: "main";
  snapshotId: "s-1";
  targetSha: "a1b2c3d4e5f6";
}
export interface ProtoNode {
  id: string;
  kind: NodeKind;
  name: string;
  summary: string;
  evidence: EvidenceLevel;
}
export interface ProtoEdge {
  from: string;
  to: string;
  relation: "uses" | "learns" | "prerequisite" | "evidence";
  evidence: EvidenceLevel;
}

export const project: ProtoProject = {
  id: "p-demo",
  name: "demo-shop",
  branch: "main",
  snapshotId: "s-1",
  targetSha: "a1b2c3d4e5f6",
};

export const nodes: ProtoNode[] = [
  { id: "f-checkout", kind: "feature", name: "결제", summary: "장바구니 금액을 확정하고 Stripe 결제를 만든 뒤 주문을 저장한다.", evidence: "confirmed" },
  { id: "f-login", kind: "feature", name: "로그인", summary: "이메일·비밀번호를 확인하고 서버 세션을 발급한다.", evidence: "confirmed" },
  { id: "t-react", kind: "technology", name: "React", summary: "결제·로그인 화면의 컴포넌트와 폼 상태를 그린다.", evidence: "confirmed" },
  { id: "t-postgres", kind: "technology", name: "PostgreSQL", summary: "주문·세션 행을 저장한다. 주문 저장은 트랜잭션 안에서 실행된다.", evidence: "confirmed" },
  { id: "t-stripe", kind: "technology", name: "Stripe", summary: "결제 의도 생성과 결제 완료 웹훅을 제공한다.", evidence: "inferred" },
  { id: "m-transaction", kind: "module", name: "트랜잭션", summary: "주문 저장과 재고 차감을 하나의 단위로 묶어, 중간 실패 시 모두 되돌리는 방법.", evidence: "confirmed" },
  { id: "m-session", kind: "module", name: "세션", summary: "로그인 상태를 서버에 저장하고 쿠키로 다시 찾는 방법.", evidence: "confirmed" },
  { id: "m-webhook", kind: "module", name: "웹훅", summary: "외부 서비스가 보낸 결제 완료 알림을 검증하고 한 번만 처리하는 방법.", evidence: "inferred" },
];

export const edges: ProtoEdge[] = [
  { from: "f-checkout", to: "t-react", relation: "uses", evidence: "confirmed" },
  { from: "f-checkout", to: "t-postgres", relation: "uses", evidence: "confirmed" },
  { from: "f-checkout", to: "t-stripe", relation: "uses", evidence: "inferred" },
  { from: "f-login", to: "t-react", relation: "uses", evidence: "confirmed" },
  { from: "f-login", to: "t-postgres", relation: "uses", evidence: "confirmed" },
  { from: "f-login", to: "t-stripe", relation: "uses", evidence: "unverified" },
  { from: "f-checkout", to: "m-transaction", relation: "learns", evidence: "confirmed" },
  { from: "f-checkout", to: "m-webhook", relation: "learns", evidence: "inferred" },
  { from: "f-login", to: "m-session", relation: "learns", evidence: "confirmed" },
  { from: "t-postgres", to: "m-transaction", relation: "learns", evidence: "confirmed" },
  { from: "t-stripe", to: "m-webhook", relation: "learns", evidence: "confirmed" },
  { from: "m-session", to: "m-transaction", relation: "prerequisite", evidence: "inferred" },
];

// Published snapshots: s-1 is current; s-0 is the previous publish the change log compares against.
export const snapshotSha: Record<string, string | undefined> = { "s-0": "9f8e7d6c5b4a", "s-1": "a1b2c3d4e5f6" };
export const previousSnapshot = { snapshotId: "s-0", sha: "9f8e7d6c5b4a" };

export const kindLabel: Record<NodeKind, string> = { feature: "기능", technology: "기술", module: "개념" };
export const relationLabel: Record<ProtoEdge["relation"], string> = {
  uses: "사용",
  learns: "학습",
  prerequisite: "선수",
  evidence: "근거",
};
export const evidenceText: Record<EvidenceLevel, string> = { confirmed: "근거 확인", inferred: "추론", unverified: "미확인" };
export function evidenceLabel(edge: Pick<ProtoEdge, "relation" | "evidence">): string {
  return edge.relation === "uses" && edge.evidence === "unverified" ? "설치됨, 사용 미확인" : evidenceText[edge.evidence];
}

export const nodeById = new Map(nodes.map((n) => [n.id, n]));

export function getNode(id: string): ProtoNode {
  const node = nodeById.get(id);
  if (!node) {
    throw new Error(`unknown fixture node ${id}`);
  }
  return node;
}

// Line style carries the evidence level, always next to a text label; never colour alone.
export const evidenceLine: Record<EvidenceLevel, string> = { confirmed: "border-solid", inferred: "border-dashed", unverified: "border-dotted" };
