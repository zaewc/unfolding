import type { Notice } from "../ui/Dashboard";
import type { LoginFailure } from "../ui/SignIn";

export function readNotice(value: string | string[] | undefined): Notice {
  return value === "logout-failed" || value === "logout-refused" ? value : null;
}

// Only the four cause codes the API sends; anything else is ignored.
export function readLoginFailure(value: string | string[] | undefined): LoginFailure {
  return value === "cancelled" ||
    value === "invalid" ||
    value === "rejected" ||
    value === "unavailable"
    ? value
    : null;
}
