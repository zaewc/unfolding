export type FeatureDetailState =
  | "loading" | "empty" | "not-found" | "not-connected" | "error" | "partial"
  | "stale" | "limit" | "revoked" | "deleting";

export const FEATURE_COPY = {
  loading: { title: "코드 흐름을 불러오는 중", body: "로그인 상태와 기능의 흐름·근거를 확인하고 있습니다." },
  empty: { title: "코드 흐름 없음", body: "이 기능에 제공할 흐름이 없습니다. 프로젝트 지식 지도에서 다른 기능을 확인해 주세요." },
  "not-found": { title: "코드 흐름을 찾을 수 없음", body: "이 주소에서 볼 수 있는 기능 흐름이 없습니다. 아직 분석하지 않은 기능일 수도 있습니다. 프로젝트 지식 지도에서 기능과 분석 범위를 확인해 주세요." },
  "not-connected": { title: "데이터 미연결", body: "흐름·근거 데이터 소스가 아직 연결되지 않았습니다. 흐름이 없다는 뜻은 아닙니다. 연결 전에는 추적 단계·소스 발췌·근거를 표시하지 않습니다." },
  error: { title: "코드 흐름을 불러오지 못했습니다", body: "로그인 상태 또는 흐름·근거를 확인하지 못했습니다. 잠시 뒤 다시 시도해 주세요." },
  partial: { title: "일부 흐름 확인 불가", body: "누락되거나 확인되지 않은 범위가 있습니다. 확인되지 않은 단계·분기·근거는 표시하지 않습니다. 프로젝트 지식 지도에서 분석 범위를 확인해 주세요." },
  stale: { title: "이전 버전의 코드 흐름", body: "현재 코드와 흐름의 버전이 다를 수 있습니다. 새 버전으로 자동 전환하지 않습니다. 프로젝트 지식 지도에서 새 분석의 준비 상태를 확인해 주세요." },
  limit: { title: "한도 대기", body: "한도로 흐름 분석이 대기 중입니다. 잠시 뒤 다시 방문하거나 프로젝트 지식 지도에서 준비 상태를 확인해 주세요." },
  revoked: { title: "권한 회수", body: "저장소 접근 권한을 확인할 수 없어 흐름과 코드 근거에 접근할 수 없습니다. 홈에서 저장소 연결과 권한을 다시 확인해 주세요." },
  deleting: { title: "삭제 진행 중", body: "삭제가 완료될 때까지 흐름과 코드 근거에 접근할 수 없습니다." },
} satisfies Record<FeatureDetailState, { readonly title: string; readonly body: string }>;
