import { TransferTerms, UserConsentFields } from "@/entities/transfer-notice";
import { grant } from "../model/actions";
import { SubmitButton } from "./SubmitButton";

export function GrantForm() {
  return (
    <form action={grant} className="choices">
      <TransferTerms id="code-consent-terms" />
      <fieldset>
        <legend>동의</legend>
        <UserConsentFields terms="code-consent-terms" required />
      </fieldset>
      <SubmitButton label="동의 저장" busy="저장하는 중…" primary />
    </form>
  );
}
