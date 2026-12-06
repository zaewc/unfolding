export type LessonState =
  | "loading" | "empty" | "not-connected" | "error" | "partial"
  | "stale" | "limit" | "revoked" | "deleting";

export const LESSON_COPY = {
  loading: { title: "레슨을 불러오는 중", body: "로그인 상태와 레슨을 확인하고 있습니다." },
  empty: { title: "레슨 없음", body: "이 모듈에 제공할 레슨이 없습니다. 프로젝트 지식 지도에서 다른 모듈을 확인해 주세요." },
  "not-connected": { title: "데이터 미연결", body: "레슨·평가 데이터 소스가 아직 연결되지 않았습니다. 레슨이 없다는 뜻은 아닙니다. 연결 전에는 학습 단계·코드 근거·문항을 표시하지 않습니다." },
  error: { title: "레슨을 불러오지 못했습니다", body: "로그인 상태 또는 레슨을 확인하지 못했습니다. 잠시 뒤 다시 시도해 주세요." },
  partial: { title: "일부 레슨 내용 누락", body: "레슨에 누락된 범위가 있습니다. 확인되지 않은 설명·코드·문항은 표시하지 않습니다. 프로젝트 지식 지도에서 준비 상태를 확인해 주세요." },
  stale: { title: "이전 버전의 레슨", body: "현재 코드와 레슨의 버전이 다를 수 있습니다. 프로젝트 지식 지도에서 새 분석과 레슨의 준비 상태를 확인해 주세요." },
  limit: { title: "한도 대기", body: "한도로 레슨 작업이 대기 중입니다. 잠시 뒤 다시 방문하거나 프로젝트 지식 지도에서 준비 상태를 확인해 주세요." },
  revoked: { title: "권한 회수", body: "저장소 접근 권한을 확인할 수 없어 레슨과 코드 근거에 접근할 수 없습니다. 저장소 연결과 권한을 다시 확인해 주세요." },
  deleting: { title: "삭제 진행 중", body: "삭제가 완료될 때까지 레슨과 코드 근거에 접근할 수 없습니다." },
} satisfies Record<LessonState, { readonly title: string; readonly body: string }>;

export function returnLabel(back: string): string {
  return /^\/projects\/[^/?]+\/features\//.test(back) ? "기능 흐름으로 돌아가기" : "프로젝트 지식 지도로 돌아가기";
}
