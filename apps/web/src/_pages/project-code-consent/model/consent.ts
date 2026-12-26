import type { ProjectConsentResult } from "@/features/code-consent";
import type { ProjectConsent, ProjectConsentRead } from "@/shared/api";

export interface Message {
  tone: "status" | "alert";
  text: string;
}

/** A success is shown only when the state read from the API agrees with the query parameter (null: not read). */
export function resultMessage(result: string | string[] | undefined, granted: boolean | null): Message | null {
  switch (result as ProjectConsentResult | undefined) {
    case "granted":
      return granted === true ? { tone: "status", text: "이 프로젝트의 동의를 저장했습니다." } : null;
    case "withdrawn":
      return granted === false ? { tone: "status", text: "이 프로젝트의 동의를 철회했습니다." } : null;
    case "unchecked":
      return { tone: "alert", text: "동의를 저장하지 않았습니다. 지금 화면의 안내를 읽고 체크해 주세요." };
    case "user-consent":
      return {
        tone: "alert",
        text: "동의를 저장하지 못했습니다. 설정에서 코드 전송에 먼저 동의해야 하고, 전송 기능도 켜져 있어야 합니다.",
      };
    case "no-access":
      return {
        tone: "alert",
        text: "저장소에 접근할 수 있는지 확인하지 못해 동의를 저장하지 않았습니다. GitHub 연결을 다시 확인해 주세요.",
      };
    case "unknown":
      return {
        tone: "alert",
        text:
          granted === null
            ? "요청이 처리됐는지 확인하지 못했습니다."
            : "요청이 처리됐는지 확인하지 못했습니다. 아래 상태를 보고 다르면 다시 시도해 주세요.",
      };
    default:
      return null;
  }
}

/** granted-blocked: consented here, but the user's own consent or the switch stops it. */
export type ProjectConsentView = "granted" | "granted-blocked" | "open" | "needs-user-consent";

export function projectConsentView(consent: ProjectConsent): ProjectConsentView {
  if (consent.granted) {
    return consent.userConsentUsable ? "granted" : "granted-blocked";
  }
  return consent.userConsentUsable ? "open" : "needs-user-consent";
}

export const PROBLEMS: Record<Exclude<ProjectConsentRead["kind"], "ok">, string> = {
  "signed-out": "이 프로젝트의 동의를 보려면 먼저 로그인해야 합니다.",
  "not-found": "이 주소에서 볼 수 있는 프로젝트가 없습니다. 없거나 삭제됐거나 내 계정의 프로젝트가 아닙니다.",
  deleting: "삭제하는 중인 프로젝트입니다. 분석 작업은 멈췄고, 삭제가 끝나면 이 프로젝트의 동의 기록도 지워집니다.",
  unavailable: "서버가 응답하지 않아 동의 상태를 확인하지 못했습니다. 잠시 뒤 다시 시도해 주세요.",
};
