import { TRANSFER_NOTICE, TRANSFER_NOTICE_VERSION } from "../model/transfer-notice";

// The checkbox has no `name`, so the form never submits it. It stays disabled while the
// external AI transfer switch is off: the API refuses every grant then (#610).
export function TransferNotice() {
  return (
    <div className="mt-8">
      <fieldset>
        <legend>{TRANSFER_NOTICE.title}</legend>
        <p>{TRANSFER_NOTICE.status}</p>
        <dl id="transfer-notice" className="m-0 mb-4 text-sm wrap-anywhere break-keep">
          {TRANSFER_NOTICE.items.map((item) => (
            <div key={item.id} className="mb-3">
              <dt className="font-semibold">{item.term}</dt>
              <dd className="m-0 text-muted">{item.text}</dd>
            </div>
          ))}
          <div>
            <dt className="font-semibold">안내 버전</dt>
            <dd className="m-0 text-muted">{TRANSFER_NOTICE_VERSION} (임시)</dd>
          </div>
        </dl>
        <label className="choice">
          <input type="checkbox" disabled aria-describedby="transfer-notice" />
          <span>
            <span className="choice-name">{TRANSFER_NOTICE.consent}</span>
            <span className="choice-meta">{TRANSFER_NOTICE.unavailable}</span>
          </span>
        </label>
      </fieldset>
    </div>
  );
}
