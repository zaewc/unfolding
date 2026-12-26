import { withdraw } from "../model/actions";
import { SubmitButton } from "./SubmitButton";

/** One click, no confirmation step: withdrawing is never harder than consenting. */
export function WithdrawForm() {
  return (
    <form action={withdraw}>
      <SubmitButton label="동의 철회" busy="철회하는 중…" />
    </form>
  );
}
