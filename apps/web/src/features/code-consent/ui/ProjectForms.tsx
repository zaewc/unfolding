import { TRANSFER_NOTICE, TRANSFER_NOTICE_VERSION, TransferTerms } from "@/entities/transfer-notice";
import { grantForProject, withdrawForProject } from "../model/project-actions";
import { SubmitButton } from "./SubmitButton";

export function ProjectGrantForm({ projectId }: { projectId: string }) {
  return (
    <form action={grantForProject} className="choices">
      <input type="hidden" name="project" value={projectId} />
      <TransferTerms id="project-consent-terms" />
      <fieldset>
        <legend>이 프로젝트의 동의</legend>
        <label className="choice">
          <input
            type="checkbox"
            name="consent"
            value={TRANSFER_NOTICE_VERSION}
            required
            autoComplete="off"
            aria-describedby="project-consent-terms"
          />
          <span className="choice-name">{TRANSFER_NOTICE.consent}</span>
        </label>
      </fieldset>
      <SubmitButton label="동의 저장" busy="저장하는 중…" primary />
    </form>
  );
}

/** One click, like the user-level withdrawal. */
export function ProjectWithdrawForm({ projectId }: { projectId: string }) {
  return (
    <form action={withdrawForProject}>
      <input type="hidden" name="project" value={projectId} />
      <SubmitButton label="이 프로젝트의 동의 철회" busy="철회하는 중…" />
    </form>
  );
}
