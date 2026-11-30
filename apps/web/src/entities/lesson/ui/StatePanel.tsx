import { StateNotice, SYSTEM_STATES, type SystemState } from "@/shared/prototype";

// Review states shared by the lesson and Code Anatomy screens: the eight system slugs plus no-code.
export const LESSON_STATES = [...SYSTEM_STATES, "no-code"] as const;
export type ProtoState = (typeof LESSON_STATES)[number] | null;

const text = (what: string): Record<SystemState, { title: string; body: string }> => ({
  loading: { title: `${what}을 불러오는 중입니다`, body: "게시된 분석에서 내용을 읽고 있습니다. 현재 위치와 돌아갈 곳은 유지됩니다." },
  empty: { title: `게시된 ${what}이 아직 없습니다`, body: "이 대상에 대한 분석 결과가 게시되지 않았습니다. 지도에서 다른 대상을 고르거나 분석을 기다려 주세요." },
  error: { title: "근거를 불러오지 못했습니다", body: "네트워크 오류입니다. 현재 위치와 선택은 그대로 두었습니다. 근거만 다시 요청해 주세요." },
  partial: { title: `${what}의 일부만 확인되었습니다`, body: "정적 근거로 확인한 부분까지만 보여줍니다. 확인하지 못한 경계 뒤는 비워 두고 “이후 흐름 미확인”으로 표시합니다." },
  stale: { title: "코드가 바뀌어 이 내용이 오래되었을 수 있습니다", body: "새 분석이 게시되었습니다. 지금 내용은 열었던 SHA에 고정되어 있으며, 새 버전으로 이동해야 바뀝니다." },
  limit: { title: "분석 한도에 도달해 새 버전이 대기 중입니다", body: "계정의 분석 한도가 다시 채워지면 새 버전을 만듭니다. 그동안 마지막 게시 내용을 그대로 보여줍니다." },
  revoked: { title: "저장소 접근 권한이 회수되었습니다", body: "권한이 없어 코드 근거와 흐름을 보여줄 수 없습니다. 저장소를 다시 연결하면 이어서 볼 수 있습니다." },
  deleting: { title: "이 프로젝트의 데이터를 삭제하는 중입니다", body: "삭제가 시작되어 코드 근거와 학습 내용에 더 이상 접근할 수 없습니다. 완료되면 목록에서 사라집니다." },
});

export function StatePanel({ state, what = "레슨" }: { state: Exclude<ProtoState, null>; what?: string }) {
  if (state === "no-code")
    {return <StateNotice state="empty" title="이 단계에 연결된 코드가 없습니다" body="근거 코드를 찾지 못해 발췌를 보여주지 않습니다. 설명은 미확인으로 표시되며 재분석 후 다시 확인할 수 있습니다." />;}
  return <StateNotice state={state} {...text(what)[state]} />;
}
