import type { Failure } from "@/shared/api";

// Same shapes as shared/api; repeated because node --test cannot resolve "@/".
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const CURSOR = /^[A-Za-z0-9_=-]{1,256}$/;

type Query = string | string[] | undefined;

export function readIntegration(value: string): string | null {
  return UUID.test(value) ? value : null;
}

export function readCursor(value: Query): string | null {
  return typeof value === "string" && CURSOR.test(value) ? value : null;
}

export type CreateError = "invalid" | "forbidden" | "deleting" | "unavailable";

export function readCreateError(value: Query): CreateError | null {
  return value === "invalid" ||
    value === "forbidden" ||
    value === "deleting" ||
    value === "unavailable"
    ? value
    : null;
}

/** Why the last "create project" attempt came back here. */
export const CREATE_ERRORS: Record<CreateError, string> = {
  invalid:
    "선택한 저장소나 브랜치를 서버가 받아들이지 않았습니다. 브랜치 이름을 확인하고 다시 골라 주세요.",
  forbidden:
    "저장소를 고른 뒤 접근 권한이 바뀌었거나 이 연결을 쓸 수 없게 되었습니다. 아래 목록을 다시 확인해 주세요.",
  deleting: "이 연결은 삭제 중이라 프로젝트를 만들 수 없습니다.",
  unavailable:
    "프로젝트를 만들었는지 확인하지 못했습니다. 잠시 뒤 같은 저장소와 브랜치로 다시 시도해 주세요.",
};

export interface ListProblem {
  title: string;
  body: string;
  /** retry: reload this page. reconnect: go back to the install step. */
  next: "retry" | "reconnect" | "sign-in";
}

/** The page body when the repository list could not be shown. */
export function listProblem(failure: Failure): ListProblem {
  switch (failure.kind) {
    case "signed-out":
      return {
        title: "로그인이 필요합니다",
        body: "저장소를 고르려면 먼저 로그인해야 합니다.",
        next: "sign-in",
      };
    case "forbidden":
      return {
        title: "이 연결의 저장소를 볼 수 없습니다",
        body: "연결이 없거나, 해제되었거나, 내 계정으로 접근할 수 없는 연결일 수 있습니다. 서버의 저장소 목록 기능이 아직 준비되지 않았을 때도 이렇게 보입니다. GitHub 연결부터 다시 확인해 주세요.",
        next: "reconnect",
      };
    case "deleting":
      return {
        title: "연결을 삭제하는 중입니다",
        body: "삭제 중인 연결로는 저장소를 고를 수 없습니다.",
        next: "reconnect",
      };
    case "invalid":
    case "unavailable":
      return {
        title: "저장소 목록을 불러올 수 없습니다",
        body: "서버의 저장소 목록 기능이 아직 준비되지 않았거나 응답하지 않았습니다. 잠시 뒤 다시 시도해 주세요.",
        next: "retry",
      };
  }
}
