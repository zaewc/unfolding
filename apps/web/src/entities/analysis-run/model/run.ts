// Analysis run states shown to the user (docs/product/user-flows.md §2).
// Job states (contracts/github-projects.md #69) plus the awaiting_review/ready analysis
// states. The API reports no stage, queue position or file count yet, so they are optional. No completion
// percentage or time estimate is ever derived here: only facts the server reports.

export const ANALYSIS_STAGES = [
  { id: "scope", label: "범위 고정" },
  { id: "collect", label: "안전한 수집" },
  { id: "extract", label: "결정적 추출" },
  { id: "interpret", label: "기능·기술 해석" },
  { id: "verify", label: "교차 검증" },
] as const;

export type StageId = (typeof ANALYSIS_STAGES)[number]["id"];
export type WaitReason = "queue" | "budget" | "daily-limit" | "user-limit" | "retry";
export type FailureReason =
  | "scope-exceeded" | "provider-unavailable" | "verification-failed" | "permission-lost"
  | "limit" | "commit-not-found" | "consent-required"
  | "source-unavailable" | "source-unsupported" | "internal";

interface RunBase { readonly targetSha: string; readonly branch: string }

export type AnalysisRun = RunBase & (
  | { readonly kind: "queued"; readonly wait: WaitReason; readonly position?: number; /** ISO 8601 */ readonly resumesAt?: string }
  | { readonly kind: "running"; readonly stage?: StageId; readonly files?: { readonly done: number; readonly total: number } }
  | { readonly kind: "cancel-requested"; readonly stage?: StageId }
  | { readonly kind: "cancelled"; readonly stage?: StageId }
  | { readonly kind: "failed"; readonly stage?: StageId; readonly reason: FailureReason }
  | { readonly kind: "awaiting-review" }
  | { readonly kind: "done-without-ai" }
  | { readonly kind: "ready" }
);

export type RunKind = AnalysisRun["kind"];

/** What the analysis screen can show. "none" is a confirmed absence; "not-connected" is not. */
export type AnalysisScreen =
  | { readonly kind: "loading" }
  | { readonly kind: "none" }
  | { readonly kind: "not-connected" }
  | { readonly kind: "not-found" }
  | { readonly kind: "revoked" }
  | { readonly kind: "deleting" }
  | { readonly kind: "error" }
  | { readonly kind: "run"; readonly projectId: string; readonly run: AnalysisRun };

/** Transitions the screen must follow; anything else is a server bug, not a new state. */
export const RUN_TRANSITIONS = {
  queued: ["running", "cancel-requested", "cancelled", "failed"],
  // A run that reaches an AI limit goes back to the queue until the limit resets.
  running: ["running", "queued", "awaiting-review", "done-without-ai", "failed", "cancel-requested"],
  "cancel-requested": ["cancelled"],
  cancelled: ["queued"],
  failed: ["queued"],
  "awaiting-review": ["ready", "queued"],
  "done-without-ai": ["queued"],
  ready: ["queued"],
} as const satisfies Record<RunKind, readonly RunKind[]>;

export function canTransition(from: RunKind, to: RunKind): boolean {
  return (RUN_TRANSITIONS[from] as readonly RunKind[]).includes(to);
}

export type StageStatus = "done" | "current" | "failed" | "stopped" | "pending";
export type RunAction = "cancel" | "retry" | "narrow-scope" | "open-review" | "open-overview";

export interface RunView {
  readonly title: string;
  readonly body: string;
  readonly facts: readonly string[];
  readonly tone: "status" | "alert";
  readonly busy: boolean;
  readonly stages: readonly { readonly id: StageId; readonly label: string; readonly status: StageStatus }[];
  readonly actions: readonly RunAction[];
}

const WAIT_COPY: Record<WaitReason, string> = {
  queue: "앞선 분석 작업이 끝나면 시작합니다.",
  budget: "서비스 전체의 하루 AI 예산을 다 써서 대기 중입니다. 예산이 초기화되면 차례가 오는 대로 자동으로 다시 시도합니다.",
  "daily-limit": "AI 공급자의 하루 한도에 도달해 대기 중입니다. 한도가 초기화되면 차례가 오는 대로 자동으로 다시 시도합니다.",
  "user-limit": "오늘 내가 쓸 수 있는 AI 사용량을 다 써서 대기 중입니다. 상한이 초기화되면 차례가 오는 대로 자동으로 다시 시도합니다.",
  retry: "일시적인 오류로 멈췄습니다. 자동으로 다시 시도합니다.",
};

const FAILURE_COPY: Record<FailureReason, { title: string; body: string; actions: readonly RunAction[] }> = {
  "scope-exceeded": {
    title: "분석 범위 초과",
    body: "저장소 크기나 지원 범위가 한도를 넘었습니다. 전체 분석 성공으로 처리하지 않았습니다. 제외 범위를 확인하고 범위를 줄여 새로 시작해 주세요.",
    actions: ["narrow-scope"],
  },
  "provider-unavailable": {
    title: "AI 공급자 일시 장애",
    body: "자동 재시도 상한에 도달했습니다. 다시 시작하면 마지막으로 검증된 단계부터 이어서 진행합니다.",
    actions: ["retry"],
  },
  "verification-failed": {
    title: "근거 검증 실패",
    body: "코드 근거로 확인되지 않은 결과를 격리했습니다. 검증되지 않은 결과로는 학습을 만들지 않습니다.",
    actions: ["retry"],
  },
  "permission-lost": {
    title: "저장소 권한 회수",
    body: "저장소 접근 권한을 확인할 수 없어 분석을 중단했습니다. 저장소 연결과 권한을 다시 확인해 주세요.",
    actions: [],
  },
  limit: {
    title: "AI 한도로 분석 중단",
    body: "AI 사용 한도가 풀리기를 기다렸지만 최대 대기 시간을 넘었거나, 이 분석이 하루 한도보다 큽니다. 분석 결과를 게시하지 않았습니다.",
    actions: ["retry"],
  },
  "commit-not-found": {
    title: "분석할 commit 없음",
    body: "저장소에서 이 commit을 찾지 못했습니다. branch가 바뀌었을 수 있습니다.",
    actions: ["retry"],
  },
  "source-unavailable": {
    title: "GitHub 일시 장애 또는 요청 한도",
    body: "GitHub에서 코드를 가져오지 못했고 자동 재시도 상한에 도달했습니다. 분석 결과를 게시하지 않았습니다.",
    actions: ["retry"],
  },
  "source-unsupported": {
    title: "읽을 수 없는 소스",
    body: "저장소에 안전하게 풀 수 없는 경로나 파일이 있어 분석을 중단했습니다.",
    actions: [],
  },
  "consent-required": {
    title: "코드 전송 동의 필요",
    body: "대기하는 동안 코드 전송 동의가 철회됐거나 전송이 꺼져 AI 분석을 중단했습니다.",
    actions: ["retry"],
  },
  internal: {
    title: "분석 실패",
    body: "분석을 끝내지 못했습니다. 분석 결과를 게시하지 않았습니다.",
    actions: ["retry"],
  },
};

/** The API sends UTC; the limits reset on Korean days. */
function koreanTime(iso: string): string {
  const at = new Intl.DateTimeFormat("ko-KR", { timeZone: "Asia/Seoul", dateStyle: "long", timeStyle: "short" });
  return `${at.format(new Date(iso))} (한국 시간)`;
}

function stagesFor(current: StageId | undefined, at: "current" | "failed" | "stopped" | "all-done" | "none") {
  // Without a reported stage a list would claim that every stage is still pending.
  if (!current && (at === "current" || at === "failed" || at === "stopped")) {
    return [];
  }
  const index = current ? ANALYSIS_STAGES.findIndex((stage) => stage.id === current) : -1;
  return ANALYSIS_STAGES.map((stage, i) => {
    let status: StageStatus = "pending";
    if (at === "all-done" || i < index) {
      status = "done";
    } else if (i === index && at !== "none") {
      status = at;
    }
    return { id: stage.id, label: stage.label, status };
  });
}

export function describeRun(run: AnalysisRun): RunView {
  const facts = [`branch ${run.branch}`, `commit ${run.targetSha.slice(0, 12)} 기준으로 고정`];
  switch (run.kind) {
    case "queued":
      if (run.position !== undefined) {
        facts.push(`대기 순서 ${run.position}번째`);
      }
      if (run.resumesAt) {
        facts.push(`${koreanTime(run.resumesAt)} 이후 다시 시도 예정`);
      }
      return { title: "시작 대기", body: WAIT_COPY[run.wait], facts, tone: "status", busy: true, stages: stagesFor(undefined, "none"), actions: ["cancel"] };
    case "running":
      if (run.files) {
        facts.push(`처리한 파일 ${run.files.done} / ${run.files.total}`);
      }
      return {
        title: run.stage ? `분석 중: ${ANALYSIS_STAGES.find((s) => s.id === run.stage)?.label}` : "분석 중",
        body: run.stage
          ? "완료 예상 시간은 근거가 없어 표시하지 않습니다. 표시된 단계는 마지막으로 확인한 작업 상태입니다."
          : "완료 예상 시간은 근거가 없어 표시하지 않습니다. 새로고침하면 최신 상태를 확인합니다.",
        facts, tone: "status", busy: true, stages: stagesFor(run.stage, "current"), actions: ["cancel"],
      };
    case "cancel-requested":
      return {
        title: "취소 요청됨",
        body: "새 요청과 게시를 멈췄습니다. 이미 실행 중인 호출이 끝났는지 확인하는 중이며, 취소 전 사용량은 청구될 수 있습니다.",
        facts, tone: "status", busy: true, stages: stagesFor(run.stage, "stopped"), actions: [],
      };
    case "cancelled":
      return {
        title: "분석 취소됨",
        body: "분석 결과를 게시하지 않았습니다. 취소 전에 발생한 사용량은 설정의 사용량에서 확인할 수 있습니다.",
        facts, tone: "status", busy: false, stages: stagesFor(run.stage, "stopped"), actions: ["retry"],
      };
    case "failed": {
      const copy = FAILURE_COPY[run.reason];
      return { title: copy.title, body: copy.body, facts, tone: "alert", busy: false, stages: stagesFor(run.stage, "failed"), actions: copy.actions };
    }
    case "awaiting-review":
      return {
        title: "결과 확인 필요",
        body: "검증된 기능·기술 후보가 준비됐습니다. 근거를 확인하고 수용·수정·기각해야 학습 경로를 만들 수 있습니다.",
        facts, tone: "status", busy: false, stages: stagesFor(undefined, "all-done"), actions: ["open-review"],
      };
    case "done-without-ai":
      return {
        title: "AI 없이 분석 완료",
        body: "코드를 AI에 보내지 않고 분석했습니다. 기능·기술 후보는 AI 분석에서만 만들어지므로 확인할 후보가 없습니다.",
        facts, tone: "status", busy: false, stages: [], actions: ["open-overview"],
      };
    case "ready":
      return {
        title: "분석 완료",
        body: "확인한 결과로 지식 지도와 학습 경로를 탐색할 수 있습니다.",
        facts, tone: "status", busy: false, stages: stagesFor(undefined, "all-done"), actions: ["open-overview"],
      };
  }
}
