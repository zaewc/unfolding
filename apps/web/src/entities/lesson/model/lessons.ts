// Synthetic lesson and Code Anatomy fixture for the #198/#240 prototype. Not repository data.
// IDs follow the shared contract in entities/knowledge-graph.

// Same union as EvidenceLevel in entities/knowledge-graph. Entities may not import each other (FSD lint),
// so it is restated here. Screens index the graph's evidence labels with it, so a level added only here fails typecheck.
type EvidenceLevel = "confirmed" | "inferred" | "unverified";

export interface CodeRef {
  path: string;
  symbol: string;
  lines: string;
  excerpt: string;
}

export interface ProtoLesson {
  id: string;
  moduleId: string;
  title: string;
  goal: string;
  snapshotId: string;
  targetSha: string;
  minutes: number;
  explain: string[];
  why: string;
  code: CodeRef;
  evidenceStep: string;
  practice: string;
  apply: string;
  review: string[];
  // Review-only fixture (long text stress); never offered as a module's lesson.
  stress?: boolean;
}

export const LESSONS: ProtoLesson[] = [
  {
    id: "l-transaction",
    moduleId: "m-transaction",
    title: "주문 저장을 한 번에 확정하기 — DB 트랜잭션",
    goal: "주문과 주문 항목을 함께 저장할 때 일부만 남지 않게 하는 방법을 코드로 설명할 수 있다.",
    snapshotId: "s-1",
    targetSha: "a1b2c3d4e5f6",
    minutes: 7,
    explain: [
      "결제 요청이 들어오면 서버는 주문 한 건과 주문 항목 여러 건을 데이터베이스에 씁니다. 이 쓰기 중 하나만 실패하면 주문은 있는데 항목이 없는, 설명할 수 없는 상태가 남습니다. 트랜잭션은 이 쓰기들을 하나의 묶음으로 다뤄서, 모두 성공했을 때만 확정(commit)하고 하나라도 실패하면 전부 되돌립니다(rollback).",
      "위 코드에서 withTransaction은 연결 하나를 빌려 BEGIN을 보낸 뒤, 넘겨받은 함수를 실행합니다. 함수가 예외 없이 끝나면 COMMIT, 예외가 나면 ROLLBACK을 보내고 예외를 다시 던집니다. 그래서 호출하는 쪽은 실패를 평소처럼 처리하면 되고, 반쯤 저장된 주문은 남지 않습니다.",
      "주의할 점은 트랜잭션 안에서 외부 결제 API를 부르지 않는다는 것입니다. 이 저장소에서는 주문을 먼저 확정한 뒤 결제를 요청하고, 결제 결과는 나중에 웹훅으로 받습니다. 이 순서가 왜 필요한지는 웹훅 처리 레슨에서 이어서 다룹니다.",
    ],
    why: "결제 흐름에서 데이터가 실제로 묶여 저장되는 곳이 이 함수 하나뿐이기 때문입니다. 주문 생성 코드(lib/orders/create.ts)가 이 함수를 호출하는 것을 정적으로 확인했습니다.",
    code: {
      path: "lib/db/transaction.ts",
      symbol: "withTransaction",
      lines: "8–21",
      excerpt: `export async function withTransaction<T>(run: (tx: Tx) => Promise<T>) {
  const client = await pool.connect();
  try {
    await client.query("BEGIN");
    const result = await run(client);
    await client.query("COMMIT");
    return result;
  } catch (error) {
    await client.query("ROLLBACK");
    throw error;
  } finally {
    client.release();
  }
}`,
    },
    evidenceStep: "step-db",
    practice: "run 함수 안에서 두 번째 INSERT가 실패하면 첫 번째 INSERT는 어떻게 되는지, 코드의 어느 줄 때문인지 설명해 보세요.",
    apply: "결제 요청(Stripe 호출)을 withTransaction 안으로 옮기면 어떤 문제가 생길 수 있는지 이 저장소의 흐름으로 설명해 보세요.",
    review: ["BEGIN·COMMIT·ROLLBACK이 각각 실행되는 조건", "외부 호출을 트랜잭션 밖에 두는 이유", "다음: 웹훅 처리"],
  },
  {
    id: "l-session",
    moduleId: "m-session",
    title: "요청마다 사용자를 찾는 방법 — 세션 쿠키",
    goal: "세션 쿠키가 어떻게 사용자 정보로 바뀌는지 코드로 설명할 수 있다.",
    snapshotId: "s-0",
    targetSha: "9f8e7d6c5b4a",
    minutes: 6,
    explain: [
      "로그인에 성공하면 서버는 임의의 세션 ID를 만들어 쿠키로 보내고, 같은 ID를 서버 저장소에 사용자와 함께 기록합니다. 이후 요청에서는 쿠키의 ID로 저장소를 찾아 사용자를 알아냅니다. 쿠키에는 사용자 정보 자체가 아니라 찾아갈 열쇠만 들어 있습니다.",
      "readSession은 쿠키가 없거나 저장소에 ID가 없으면 로그인하지 않은 상태로 돌려줍니다. 만료 시각이 지난 세션도 같은 결과입니다. 그래서 화면은 '로그인됨'과 '로그인 안 됨' 두 경우만 다루면 됩니다.",
    ],
    why: "결제를 포함한 모든 보호된 요청이 이 함수를 거쳐 사용자를 확인합니다. 다만 이 레슨은 이전 분석(s-0) 기준이라 지금 코드와 다를 수 있습니다.",
    code: {
      path: "lib/auth/session.ts",
      symbol: "readSession",
      lines: "14–24",
      excerpt: `export async function readSession(cookie?: string) {
  if (!cookie) return { kind: "signed-out" } as const;
  const row = await sessions.find(cookie);
  if (!row || row.expiresAt < Date.now()) {
    return { kind: "signed-out" } as const;
  }
  return { kind: "signed-in", userId: row.userId } as const;
}`,
    },
    evidenceStep: "step-entry",
    practice: "만료된 세션 쿠키로 요청하면 readSession은 무엇을 돌려주는지, 어느 줄 때문인지 설명해 보세요.",
    apply: "결제 요청 처리기에서 readSession 결과가 signed-out이면 어떤 응답을 보내야 하는지 이 저장소 기준으로 설명해 보세요.",
    review: ["쿠키에 들어 있는 것과 서버에 있는 것", "만료 처리 위치", "다음: DB 트랜잭션"],
  },
  {
    id: "l-long-read",
    moduleId: "m-transaction",
    stress: true,
    title: "주문·주문 항목·재고 예약·결제 대기 기록을 하나의 직렬화 가능한 트랜잭션으로 확정하고 실패 시 전부 되돌리는 방법 — 긴 본문 검토용 레슨",
    goal: "여러 테이블에 걸친 쓰기를 하나의 확정 단위로 묶는 이유와, 격리 수준·재시도·외부 호출 분리가 왜 함께 필요한지를 이 저장소의 실제 경로와 심볼 이름으로 설명할 수 있다.",
    snapshotId: "s-1",
    targetSha: "a1b2c3d4e5f6",
    minutes: 10,
    explain: [
      "이 레슨은 긴 본문과 긴 경로·심볼 이름이 200% 글자 확대와 좁은 화면에서도 겹치거나 잘리지 않는지 확인하기 위한 합성 fixture입니다. 결제 요청이 들어오면 서버는 주문 한 건, 주문 항목 여러 건, 상품별 재고 예약 여러 건, 그리고 결제 대기 기록 한 건을 차례로 씁니다. 이 네 종류의 쓰기 가운데 어느 하나라도 중간에 실패하면 주문은 있는데 재고는 예약되지 않았거나, 재고는 줄었는데 주문이 없는, 사용자에게도 운영자에게도 설명할 수 없는 상태가 남습니다.",
      "createOrderWithLineItemsAndInventoryReservationInsideSerializableTransaction은 연결 하나를 빌려 격리 수준을 SERIALIZABLE로 올린 뒤 BEGIN을 보내고, 넘겨받은 작업을 순서대로 실행합니다. 모든 작업이 예외 없이 끝나면 COMMIT을 보내고, 직렬화 충돌(SQLSTATE 40001)이 나면 정해진 횟수까지 처음부터 다시 시도하며, 그 밖의 예외는 ROLLBACK 후 그대로 다시 던집니다. 그래서 호출하는 쪽은 성공 아니면 아무것도 저장되지 않은 실패라는 두 경우만 다루면 됩니다.",
      "재시도는 트랜잭션 전체를 처음부터 다시 실행한다는 뜻이므로, 트랜잭션 안의 코드는 여러 번 실행되어도 바깥에 흔적을 남기지 않아야 합니다. 그래서 Stripe 결제 요청이나 이메일 발송 같은 외부 호출은 트랜잭션 안에 두지 않고, 결제 대기 기록(transactional outbox)만 같은 트랜잭션에 쓴 뒤 확정 이후 별도 작업이 그 기록을 읽어 외부 호출을 합니다. 이 순서 덕분에 재시도가 일어나도 결제가 두 번 요청되지 않습니다.",
    ],
    why: "결제 흐름에서 여러 테이블의 쓰기가 실제로 하나로 묶이는 곳이 이 함수뿐이기 때문입니다. packages/commerce-platform/src/server/orders/http/handlers/postCheckoutRequestHandler.ts가 이 함수를 호출하는 것을 정적으로 확인했습니다(합성 예시).",
    code: {
      path: "packages/commerce-platform/src/server/orders/persistence/transactional-outbox/createOrderWithLineItemsAndInventoryReservation.ts",
      symbol: "createOrderWithLineItemsAndInventoryReservationInsideSerializableTransaction",
      lines: "41–96",
      excerpt: `export async function createOrderWithLineItemsAndInventoryReservationInsideSerializableTransaction(draft: ValidatedCheckoutDraftWithPricingSnapshot) {
  return withSerializableTransactionAndBoundedRetryOnSerializationFailure(async (tx) => {
    const order = await insertOrderHeaderReturningIdentifier(tx, draft.customerAccountIdentifier, draft.pricingSnapshot);
    await insertOrderLineItemsInSingleStatement(tx, order.id, draft.lineItemsWithResolvedProductVariants);
    await reserveInventoryForEachLineItemOrThrowInsufficientStock(tx, draft.lineItemsWithResolvedProductVariants);
    await appendPaymentRequestToTransactionalOutbox(tx, { orderId: order.id, amountInMinorUnits: draft.pricingSnapshot.totalInMinorUnits });
    return order;
  });
}`,
    },
    evidenceStep: "step-db",
    practice: "reserveInventoryForEachLineItemOrThrowInsufficientStock가 세 번째 항목에서 예외를 던지면 앞서 저장한 주문 헤더와 주문 항목은 어떻게 되는지, 어느 함수의 어느 분기 때문인지 설명해 보세요.",
    apply: "appendPaymentRequestToTransactionalOutbox 대신 트랜잭션 안에서 Stripe 결제 요청을 바로 보내도록 바꾸면, 직렬화 충돌로 재시도가 일어났을 때 어떤 일이 생기는지 이 저장소의 흐름으로 설명해 보세요.",
    review: ["SERIALIZABLE 격리와 재시도가 함께 필요한 이유", "트랜잭션 안의 코드가 여러 번 실행되어도 안전해야 하는 이유", "transactional outbox로 외부 호출을 확정 이후로 미루는 방법"],
  },
];

export type EdgeKind = "call" | "return" | "data";

export interface FlowStep {
  id: string;
  role: string; // 진입 / 처리 / DB 호출 / 외부 호출 / 응답
  title: string;
  does: string;
  ref: CodeRef | null;
  moduleId?: string;
  // Edge from the previous step into this one.
  edgeIn?: { kind: EdgeKind; label: string; evidence: EvidenceLevel };
  branch?: { condition: string; outcome: string }[];
  asyncBefore?: string;
  unconfirmedAfter?: string;
}

export const CHECKOUT_FLOW: FlowStep[] = [
  {
    id: "step-entry",
    role: "진입",
    title: "POST /api/checkout 요청 처리기",
    does: "요청 본문(장바구니 ID)과 세션 쿠키를 받아 사용자를 확인한다.",
    ref: { path: "app/api/checkout/route.ts", symbol: "POST", lines: "12–30", excerpt: "const session = await readSession(cookie);\nif (session.kind !== \"signed-in\") return unauthorized();" },
    moduleId: "m-session",
  },
  {
    id: "step-validate",
    role: "처리",
    title: "장바구니 검사",
    does: "장바구니 항목의 재고와 가격을 확인해 주문 초안을 만든다.",
    ref: { path: "lib/cart/validate.ts", symbol: "validateCart", lines: "5–40", excerpt: "if (item.stock < item.quantity) return { ok: false, reason: \"out-of-stock\" };" },
    edgeIn: { kind: "call", label: "장바구니 ID", evidence: "confirmed" },
    branch: [
      { condition: "재고 있음", outcome: "다음 단계(주문 저장)로 진행" },
      { condition: "재고 없음", outcome: "409 응답을 반환하고 종료" },
    ],
  },
  {
    id: "step-db",
    role: "DB 호출",
    title: "주문 저장 (트랜잭션)",
    does: "주문과 주문 항목을 한 트랜잭션으로 저장하고 주문 ID를 돌려준다.",
    ref: { path: "lib/db/transaction.ts", symbol: "withTransaction", lines: "8–21", excerpt: "await client.query(\"BEGIN\");\nconst result = await run(client);\nawait client.query(\"COMMIT\");" },
    moduleId: "m-transaction",
    edgeIn: { kind: "data", label: "주문 초안", evidence: "confirmed" },
  },
  {
    id: "step-stripe",
    role: "외부 호출",
    title: "Stripe 결제 요청",
    does: "주문 금액으로 결제 요청을 만든다. 결제 확정은 이 요청의 응답이 아니라 나중의 웹훅으로 받는다.",
    ref: { path: "lib/payments/stripe.ts", symbol: "createPaymentIntent", lines: "9–18", excerpt: "return stripe.paymentIntents.create({ amount, currency: \"krw\", metadata: { orderId } });" },
    moduleId: "m-webhook",
    edgeIn: { kind: "call", label: "주문 금액·주문 ID", evidence: "inferred" },
    asyncBefore: "비동기 경계 — 결제 확정은 대기 후 웹훅(app/api/webhooks/stripe)으로 작업 인계",
    unconfirmedAfter: "Stripe 내부와 웹훅 도착 이후 흐름은 정적 근거로 추적하지 못했다.",
  },
  {
    id: "step-response",
    role: "응답",
    title: "201 응답",
    does: "주문 ID와 결제 클라이언트 키를 응답으로 돌려준다.",
    ref: null,
    edgeIn: { kind: "return", label: "주문 ID·결제 키", evidence: "unverified" },
  },
];

// D5: the lesson for each LearningModule. Code Anatomy exists only for the checkout feature.
export const lessonByModule: Record<string, string | undefined> = Object.fromEntries(LESSONS.filter((l) => !l.stress).map((l) => [l.moduleId, l.id]));
export const FLOW_FEATURE = "f-checkout";

// Trace: follow call/return/data edges from a start step. An unverified edge or a step marked
// unconfirmedAfter is an unresolved boundary: the trace stops there instead of guessing a path.
export type TraceDir = "forward" | "backward";
export function tracePath(startId: string, dir: TraceDir): { path: FlowStep[]; boundary: boolean } | null {
  const start = CHECKOUT_FLOW.findIndex((step) => step.id === startId);
  if (start < 0) {return null;}
  const path = [CHECKOUT_FLOW[start]];
  const delta = dir === "forward" ? 1 : -1;
  for (let i = start + delta; i >= 0 && i < CHECKOUT_FLOW.length; i += delta) {
    const [before, after] = dir === "forward" ? [CHECKOUT_FLOW[i - 1], CHECKOUT_FLOW[i]] : [CHECKOUT_FLOW[i], CHECKOUT_FLOW[i + 1]];
    if (before.unconfirmedAfter || after.edgeIn?.evidence === "unverified") {return { path, boundary: true };}
    path.push(CHECKOUT_FLOW[i]);
  }
  return { path, boundary: false };
}
