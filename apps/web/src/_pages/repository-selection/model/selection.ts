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

export type CreateError =
  | "invalid"
  | "consent-incomplete"
  | "consent-unread"
  | "consent-refused"
  | "consent-unknown"
  | "forbidden"
  | "not-found"
  | "deleting"
  | "rate-limited"
  | "unavailable";

export function readCreateError(value: Query): CreateError | null {
  return typeof value === "string" && Object.hasOwn(CREATE_ERRORS, value) ? (value as CreateError) : null;
}

/** Why the last "create project" attempt came back here. */
export const CREATE_ERRORS: Record<CreateError, string> = {
  invalid:
    "선택한 저장소나 브랜치를 받아들일 수 없거나, 외부 AI 전송 안내가 그 사이 바뀌었습니다. 브랜치 이름을 확인하고 저장소를 다시 골라 주세요. 전송에 동의하려면 안내를 다시 읽고 체크해 주세요.",
  "consent-incomplete":
    "외부 AI로 코드를 보내려면 전송 동의 두 개와 만 14세 이상 확인이 모두 필요합니다. 이번에 체크한 동의는 저장하지 않았습니다. 저장소를 다시 고르고 모두 체크하거나, 모두 비워 두고 외부 AI 없이 만들어 주세요.",
  "consent-unread":
    "외부 AI 전송 동의 상태를 확인하지 못해 프로젝트를 만들지 않았고, 이번에 체크한 동의도 저장하지 않았습니다. 잠시 뒤 다시 시도하거나, 체크하지 않고 외부 AI 없이 만들어 주세요.",
  "consent-refused":
    "서버가 외부 AI 전송 동의를 받지 않아 저장하지 않았고, 프로젝트도 만들지 않았습니다. 체크하지 않으면 외부 AI 없이 만들 수 있습니다.",
  "consent-unknown":
    "외부 AI 전송 동의를 저장했는지 확인하지 못해 프로젝트를 만들지 않았습니다. 아래 동의 상태를 확인하고 다시 시도하거나, 체크하지 않고 외부 AI 없이 만들어 주세요.",
  forbidden:
    "저장소 접근 확인이 만료되었거나 접근 권한이 바뀌었습니다. GitHub 연결을 다시 확인(재인증)한 뒤 저장소를 다시 골라 주세요.",
  "not-found":
    "고른 저장소나 브랜치를 찾을 수 없거나, 이 계정으로 접근할 수 없습니다. 목록을 다시 확인하고 브랜치 이름을 점검해 주세요.",
  deleting: "이 연결은 삭제 중이라 프로젝트를 만들 수 없습니다.",
  "rate-limited":
    "GitHub가 요청을 잠시 제한하고 있습니다. 약 1분 뒤 같은 저장소와 브랜치로 다시 시도해 주세요.",
  unavailable:
    "프로젝트를 만들었는지 확인하지 못했습니다. 잠시 뒤 같은 저장소와 브랜치로 다시 시도해 주세요.",
};

/**
 * The project was created but the consent sent with it was not saved, so this is not a
 * CREATE_ERRORS entry. The same request without the consent returns the existing project
 * (contracts/github-projects.md #558).
 */
export const CONSENT_NOT_SAVED = {
  code: "consent-required",
  title: "프로젝트는 유지되지만 이번 AI 전송 동의는 저장되지 않았어요.",
  body: "계속하려면 같은 저장소와 브랜치를 다시 고르고, 외부 AI 전송은 체크하지 않은 채 “이 저장소로 프로젝트 만들기”를 눌러 주세요. 새로 만들지 않고 기존 프로젝트로 이어집니다.",
} as const;

/** The same page again, still saying that the consent was not saved. */
export function retryPath(here: string, cursor: string | null, consentRefused: boolean): string {
  const query = new URLSearchParams();
  if (cursor !== null) {
    query.set("cursor", cursor);
  }
  if (consentRefused) {
    query.set("error", CONSENT_NOT_SAVED.code);
  }
  return query.size === 0 ? here : `${here}?${query.toString()}`;
}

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
        body: "마지막 접근 확인이 15분을 넘었거나, 연결이 해제되었거나, 접근 권한이 바뀌었습니다. GitHub 연결을 다시 확인(재인증)하면 해결되는 경우가 많습니다.",
        next: "reconnect",
      };
    case "not-found":
      return {
        title: "연결을 찾을 수 없습니다",
        body: "없거나 내 계정의 연결이 아닙니다. GitHub 연결 화면에서 다시 시작해 주세요.",
        next: "reconnect",
      };
    case "rate-limited":
      return {
        title: "GitHub가 요청을 잠시 제한하고 있습니다",
        body: "약 1분 뒤에 다시 시도해 주세요.",
        next: "retry",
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
        body: "서버가 저장소 목록을 돌려주지 않았습니다. 잠시 뒤 다시 시도해 주세요.",
        next: "retry",
      };
  }
}
