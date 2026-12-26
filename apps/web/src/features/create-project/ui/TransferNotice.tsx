import Link from "next/link";
import {
  TRANSFER_NOTICE,
  TRANSFER_NOTICE_VERSION,
  TRANSFER_UNAVAILABLE,
  TransferTerms,
  UserConsentFields,
} from "@/entities/transfer-notice";
import type { CodeConsentRead } from "@/shared/api";

const TERMS = "transfer-notice";

/** Why the boxes are disabled. "Not yet" is said only when the API said so. */
function closed(read: CodeConsentRead | null): { status: string; label: string } | null {
  if (read === null) {
    return { status: "동의 상태를 확인하는 중입니다.", label: "확인하는 중" };
  }
  if (read.kind !== "ok") {
    return {
      status:
        "동의 상태를 확인하지 못해 지금은 동의를 받을 수 없습니다. 이대로 프로젝트를 만들면 이번에는 동의를 저장하지 않습니다. 동의하려면 이 화면을 새로고침해 주세요.",
      label: "상태를 확인하지 못해 지금은 동의할 수 없습니다",
    };
  }
  return read.consent.available ? null : TRANSFER_UNAVAILABLE;
}

/**
 * Both consents, asked separately: the user's own one only while it is missing, and this
 * project's. Nothing is checked by default and the project can be made without any.
 * `read` is a hint: the API decides whether a consent is saved (#610). null: not read yet.
 */
export function TransferNotice({ read }: { read: CodeConsentRead | null }) {
  const blocked = closed(read);
  const consent = blocked === null && read?.kind === "ok" ? read.consent : null;
  return (
    <div className="mt-8">
      <fieldset>
        <legend>{TRANSFER_NOTICE.title}</legend>
        {blocked === null ? null : <p>{blocked.status}</p>}
        <TransferTerms id={TERMS} />
        {consent?.granted === false ? (
          <>
            <p>
              코드를 보내려면 아래 세 항목이 모두 필요합니다. 앞의 두 항목만 체크하면 동의는
              저장하지만 이 프로젝트의 코드는 보내지 않습니다. 하나도 체크하지 않으면 외부 AI 없이
              프로젝트를 만듭니다.
              {consent.noticeVersion === null
                ? null
                : " 전에 철회한 동의를 다시 하면, 프로젝트별 동의를 철회하지 않은 다른 프로젝트도 다시 코드를 보낼 수 있게 됩니다."}
            </p>
            {/* Tells the server that the two boxes were on the screen. */}
            <input type="hidden" name="user-consent-asked" value="yes" />
            <UserConsentFields terms={TERMS} required={false} />
          </>
        ) : null}
        {consent?.granted === true ? (
          <p>
            외부 AI로 코드를 보내는 데 이미 동의한 상태입니다. <Link href="/settings">설정</Link>에서
            철회할 수 있습니다.
            {consent.noticeVersion === TRANSFER_NOTICE_VERSION
              ? null
              : " 동의한 뒤 안내가 바뀌었습니다. 위에 있는 것이 지금 안내이고, 전에 한 동의는 그대로 적용됩니다."}
          </p>
        ) : null}
        <label className="choice">
          <input
            type="checkbox"
            name="consent"
            value={TRANSFER_NOTICE_VERSION}
            disabled={blocked !== null}
            autoComplete="off"
            aria-describedby={TERMS}
          />
          <span>
            <span className="choice-name">{TRANSFER_NOTICE.consent}</span>
            <span className="choice-meta">
              {blocked === null ? "이 저장소에만 적용됩니다." : blocked.label}
            </span>
          </span>
        </label>
      </fieldset>
    </div>
  );
}
