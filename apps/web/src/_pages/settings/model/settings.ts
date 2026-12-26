import type { CodeConsentResult } from "@/features/code-consent";
import type { CodeConsent } from "@/shared/api";

export interface Message {
  tone: "status" | "alert";
  text: string;
}

/**
 * The line shown after a submit. The result is only a query parameter, so a success is
 * shown only when the state read from the API agrees with it. `granted` is null when the
 * state could not be read.
 */
export function resultMessage(result: string | string[] | undefined, granted: boolean | null): Message | null {
  switch (result as CodeConsentResult | undefined) {
    case "granted":
      return granted === true ? { tone: "status", text: "동의를 저장했습니다." } : null;
    case "withdrawn":
      return granted === false ? { tone: "status", text: "동의를 철회했습니다." } : null;
    case "unchecked":
      return {
        tone: "alert",
        text: "동의를 저장하지 않았습니다. 지금 화면의 안내를 읽고 두 항목을 모두 체크해 주세요.",
      };
    case "grant-refused":
      return { tone: "alert", text: "서버가 동의를 받지 않아 저장하지 못했습니다." };
    case "withdraw-refused":
      return { tone: "alert", text: "서버가 요청을 거부해 철회하지 못했습니다. 다시 시도해도 해결되지 않을 수 있습니다." };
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

/** granted-off: consented, but the switch is off. unavailable: no consent is taken now. */
export type CodeConsentView = "granted" | "granted-off" | "open" | "unavailable";

export function codeConsentView(consent: CodeConsent): CodeConsentView {
  if (consent.granted) {
    return consent.available ? "granted" : "granted-off";
  }
  return consent.available ? "open" : "unavailable";
}
