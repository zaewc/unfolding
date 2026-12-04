// #59 Dashboard states. Only real data decides the state: until a project list API
// exists the source is "not-connected", which never claims the account is empty.

export type DashboardState =
  | "first-visit"
  | "pending"
  | "no-recommendation"
  | "not-connected"
  | "error";

/** Facts a future project/learning API returns; counts only, no fixture content. */
export interface DashboardFacts {
  readonly projects: number;
  readonly publishedAnalyses: number;
  readonly recommendations: number;
}

export interface DashboardCopy {
  readonly title: string;
  readonly body: string;
}

export const DASHBOARD_COPY = {
  "first-visit": {
    title: "아직 연결한 프로젝트가 없습니다",
    body: "GitHub 저장소를 연결하면 코드를 근거로 기능·기술 학습 경로를 만듭니다. 연결은 권한과 코드 전송에 동의하는 별도 단계에서 진행합니다.",
  },
  pending: {
    title: "분석이 끝나면 첫 학습을 추천합니다",
    body: "분석 결과가 게시되기 전에는 레슨과 발견을 보여주지 않습니다. 분석 진행 상황은 프로젝트에서 확인할 수 있습니다.",
  },
  "no-recommendation": {
    title: "지금 추천할 학습이 없습니다",
    body: "진행 중인 레슨을 마치거나 분석 결과를 확인해 다음 모듈을 고를 수 있습니다.",
  },
  "not-connected": {
    title: "학습 정보 미연결",
    body: "프로젝트와 학습 데이터 소스가 아직 연결되지 않았습니다. 프로젝트가 없다는 뜻은 아닙니다. 연결 전에는 이어 배우기·추천·변경을 표시하지 않습니다.",
  },
  error: {
    title: "학습 정보를 불러오지 못했습니다",
    body: "현재 학습과 추천을 읽지 못했습니다. 학습 기록은 그대로 남아 있습니다. 잠시 뒤 다시 시도해 주세요.",
  },
} satisfies Record<DashboardState, DashboardCopy>;

/**
 * First visit means no project at all; an empty dashboard has projects but nothing to start.
 * "ready" (continue, recommendation, changes) needs the progress API and is not drawn yet.
 */
export function dashboardState(facts: DashboardFacts): DashboardState | "ready" {
  if (facts.projects === 0) {
    return "first-visit";
  }
  if (facts.publishedAnalyses === 0) {
    return "pending";
  }
  return facts.recommendations === 0 ? "no-recommendation" : "ready";
}

export interface DashboardResult {
  readonly kind: DashboardState;
}

export function readDashboard(): Promise<DashboardResult> {
  return Promise.resolve({ kind: "not-connected" });
}
