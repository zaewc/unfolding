export type OverviewState =
  | "loading" | "empty" | "not-found" | "not-connected" | "error" | "partial"
  | "stale" | "limit" | "revoked" | "deleting";

export const OVERVIEW_COPY = {
  loading: { title: "지도를 불러오는 중", body: "로그인 상태와 분석 결과를 확인하고 있습니다." },
  empty: { title: "분석 결과 없음", body: "첫 방문이라면 저장소 연결과 분석 결과 확인을 먼저 진행해 주세요. 분석을 마치면 기능·기술·모듈과 코드 근거를 탐색할 수 있습니다." },
  "not-found": { title: "프로젝트를 찾을 수 없음", body: "이 주소에서 볼 수 있는 프로젝트가 없습니다. 주소를 확인하거나 홈에서 연결한 프로젝트를 다시 선택해 주세요." },
  "not-connected": { title: "데이터 미연결", body: "프로젝트·분석 결과 데이터 소스가 아직 연결되지 않았습니다. 분석 결과가 없다는 뜻은 아닙니다. 연결 전에는 지도와 학습 경로를 표시하지 않습니다." },
  error: { title: "지도를 불러오지 못했습니다", body: "로그인 상태 또는 분석 결과를 확인하지 못했습니다. 잠시 뒤 다시 시도해 주세요." },
  partial: { title: "일부만 분석됨", body: "분석에서 누락된 범위가 있습니다. 확인된 범위와 근거만 탐색하고, 누락 범위는 분석 결과에서 확인해 주세요." },
  stale: { title: "이전 버전의 분석 결과", body: "현재 코드와 분석 결과가 다를 수 있습니다. 새 분석 결과를 확인하기 전까지 기존 결과의 버전을 기준으로 읽어 주세요." },
  limit: { title: "한도 대기", body: "분석 한도로 다음 작업이 대기 중입니다. 한도와 대기 상태를 확인한 뒤 분석을 다시 진행해 주세요." },
  revoked: { title: "권한 회수", body: "저장소 접근 권한이 바뀌었거나 마지막 확인 뒤 시간이 지나 탐색을 중단했습니다. GitHub 연결에서 권한을 다시 확인해 주세요." },
  deleting: { title: "삭제 진행 중", body: "삭제가 완료될 때까지 분석 결과와 학습 경로에 접근할 수 없습니다." },
} satisfies Record<OverviewState, { readonly title: string; readonly body: string }>;
