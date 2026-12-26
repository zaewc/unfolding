import { TRANSFER_NOTICE, TRANSFER_NOTICE_VERSION } from "../model/transfer-notice";

/** The notice text with its version. Checkboxes point at `id` with aria-describedby. */
export function TransferTerms({ id }: { id: string }) {
  return (
    <dl id={id} className="m-0 mb-4 text-sm wrap-anywhere break-keep">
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
  );
}
