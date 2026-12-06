// #65 change log states. Shared system states plus the R10 failures from the IA:
// content generation failed after a successful analysis, a missed webhook and a deleted branch.
export type ChangesState =
  | "loading" | "empty" | "not-connected" | "error" | "partial"
  | "stale" | "limit" | "revoked" | "deleting"
  | "content-failed" | "webhook-missed" | "branch-deleted";

export const CHANGES_COPY = {
  loading: { title: "변경 기록을 불러오는 중", body: "두 snapshot 사이의 변경을 확인하고 있습니다. 지도와 레슨은 그동안에도 열 수 있습니다." },
  empty: { title: "변경 기록 없음", body: "비교할 이전 분석이 없거나 마지막 분석 이후 바뀐 기능·기술이 없습니다. 새 커밋이 분석되면 여기에 표시합니다." },
  "not-connected": { title: "데이터 미연결", body: "변경 비교·영향 분석 데이터 소스가 아직 연결되지 않았습니다. 변경이 없다는 뜻은 아닙니다. 연결 전에는 새 기술·새 기능·영향받은 레슨을 표시하지 않습니다." },
  error: { title: "변경 기록을 불러오지 못했습니다", body: "로그인 상태 또는 변경 기록을 확인하지 못했습니다. 학습 기록은 그대로 남아 있습니다. 잠시 뒤 다시 시도해 주세요." },
  partial: { title: "변경 기록의 일부만 확인됨", body: "비교를 마친 범위만 표시합니다. 확인하지 못한 영향받은 레슨과 재분석 항목은 비워 둡니다." },
  stale: { title: "더 새로운 커밋은 아직 비교되지 않음", body: "표시한 기록은 마지막으로 비교한 커밋까지입니다. 이후 push는 다음 분석에서 반영됩니다." },
  limit: { title: "한도 대기", body: "분석 한도로 다음 비교가 대기 중입니다. 그동안 마지막 비교 결과를 기준으로 읽어 주세요." },
  revoked: { title: "권한 회수", body: "저장소 접근 권한을 확인할 수 없어 변경 근거(경로와 코드)를 보여줄 수 없습니다. 저장소 연결과 권한을 다시 확인해 주세요." },
  deleting: { title: "삭제 진행 중", body: "삭제가 완료될 때까지 변경 기록과 근거에 접근할 수 없습니다." },
  "content-failed": { title: "분석은 끝났지만 레슨 갱신 실패", body: "새 분석 결과는 게시되었지만 영향받은 레슨을 다시 만들지 못했습니다. 기존 레슨은 이전 코드 기준으로 계속 읽을 수 있습니다." },
  "webhook-missed": { title: "변경 알림을 받지 못했을 수 있음", body: "저장소의 변경 알림이 누락되었을 수 있습니다. 최신 커밋과 다를 수 있으니 프로젝트에서 수동으로 새로고침해 주세요." },
  "branch-deleted": { title: "선택한 branch 삭제됨", body: "학습 중인 branch가 저장소에서 삭제되어 새 변경을 비교할 수 없습니다. 기존 기록은 마지막 커밋 기준으로 남아 있습니다." },
} satisfies Record<ChangesState, { readonly title: string; readonly body: string }>;
