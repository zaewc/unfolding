import { TRANSFER_NOTICE, TRANSFER_NOTICE_VERSION, TransferTerms } from "@/entities/transfer-notice";
import { grant } from "../model/actions";
import { SubmitButton } from "./SubmitButton";

// autoComplete="off" keeps a browser from restoring an old check onto a changed notice.
export function GrantForm() {
  return (
    <form action={grant} className="choices">
      <TransferTerms id="code-consent-terms" />
      <fieldset>
        <legend>동의</legend>
        <label className="choice">
          <input
            type="checkbox"
            name="consent"
            value={TRANSFER_NOTICE_VERSION}
            required
            autoComplete="off"
            aria-describedby="code-consent-terms"
          />
          <span className="choice-name">{TRANSFER_NOTICE.userConsent}</span>
        </label>
        <label className="choice">
          <input type="checkbox" name="age" value="yes" required autoComplete="off" />
          <span>
            <span className="choice-name">{TRANSFER_NOTICE.age}</span>
            <span className="choice-meta">확인했다는 사실만 저장하고 생년월일은 받지 않습니다.</span>
          </span>
        </label>
      </fieldset>
      <SubmitButton label="동의 저장" busy="저장하는 중…" primary />
    </form>
  );
}
