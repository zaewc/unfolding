import { TRANSFER_NOTICE, TRANSFER_NOTICE_VERSION } from "../model/transfer-notice";

/**
 * The user-level consent and the age confirmation, both unchecked. `terms` is the id of the
 * notice next to them. autoComplete="off" keeps a browser from restoring an old check onto
 * a changed notice.
 */
export function UserConsentFields({ terms, required }: { terms: string; required: boolean }) {
  return (
    <>
      <label className="choice">
        <input
          type="checkbox"
          name="user-consent"
          value={TRANSFER_NOTICE_VERSION}
          required={required}
          autoComplete="off"
          aria-describedby={terms}
        />
        <span className="choice-name">{TRANSFER_NOTICE.userConsent}</span>
      </label>
      <label className="choice">
        <input type="checkbox" name="age" value="yes" required={required} autoComplete="off" />
        <span>
          <span className="choice-name">{TRANSFER_NOTICE.age}</span>
          <span className="choice-meta">확인했다는 사실만 저장하고 생년월일은 받지 않습니다.</span>
        </span>
      </label>
    </>
  );
}
