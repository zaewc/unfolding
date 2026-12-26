import type { ConsentWrite } from "@/shared/api";

export const CODE_CONSENT_RESULTS = [
  "granted",
  "withdrawn",
  "unchecked",
  "grant-refused",
  "withdraw-refused",
  "unknown",
] as const;

/** What the settings page says after a submit. Never the state itself: that is read again. */
export type CodeConsentResult = (typeof CODE_CONSENT_RESULTS)[number];

/** Both boxes start unchecked; the consent box carries the version of the text shown. */
export function bothChecked(form: { consent: unknown; age: unknown }, currentNotice: number): boolean {
  return form.consent === String(currentNotice) && form.age === "yes";
}

export function settingsPath(result: CodeConsentResult | null = null): string {
  return result === null ? "/settings" : `/settings?result=${result}`;
}

export function afterWrite(action: "grant" | "withdraw", outcome: ConsentWrite): string {
  switch (outcome) {
    case "saved":
      return settingsPath(action === "grant" ? "granted" : "withdrawn");
    case "refused":
      return settingsPath(`${action}-refused`);
    case "signed-out":
      return settingsPath();
    case "unknown":
      return settingsPath("unknown");
  }
}
