import { TRANSFER_NOTICE, TRANSFER_NOTICE_VERSION, TRANSFER_UNAVAILABLE } from "../model/transfer-notice";

// The box submits the version shown next to it, and nothing when unchecked or disabled.
// `available` is a hint: the API decides whether the consent is saved (#610).
// autoComplete="off" keeps a browser from restoring an old check onto a changed notice.
export function TransferNotice({ available }: { available: boolean }) {
  return (
    <div className="mt-8">
      <fieldset>
        <legend>{TRANSFER_NOTICE.title}</legend>
        {available ? null : <p>{TRANSFER_UNAVAILABLE.status}</p>}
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
          <input
            type="checkbox"
            name="consent"
            value={TRANSFER_NOTICE_VERSION}
            disabled={!available}
            autoComplete="off"
            aria-describedby="transfer-notice"
          />
          <span>
            <span className="choice-name">{TRANSFER_NOTICE.consent}</span>
            {available ? null : <span className="choice-meta">{TRANSFER_UNAVAILABLE.label}</span>}
          </span>
        </label>
      </fieldset>
    </div>
  );
}
