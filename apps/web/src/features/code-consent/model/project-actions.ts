"use server";

import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { TRANSFER_NOTICE_VERSION } from "@/entities/transfer-notice";
import { isSessionToken, isUuid, SESSION_COOKIE, writeProjectConsent } from "@/shared/api";
import { afterProjectWrite, projectConsentPath } from "./project-result";

/** The form can carry any id: the API checks that the session's user owns it. */
async function target(form: FormData): Promise<{ token: string; project: string }> {
  const project = form.get("project");
  if (!isUuid(project)) {
    redirect("/");
  }
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  return isSessionToken(token) ? { token, project } : redirect(projectConsentPath(project));
}

export async function grantForProject(form: FormData): Promise<void> {
  const { token, project } = await target(form);
  if (form.get("consent") !== String(TRANSFER_NOTICE_VERSION)) {
    redirect(projectConsentPath(project, "unchecked"));
  }
  const outcome = await writeProjectConsent(token, project, true, TRANSFER_NOTICE_VERSION);
  redirect(afterProjectWrite(project, "grant", outcome));
}

export async function withdrawForProject(form: FormData): Promise<void> {
  const { token, project } = await target(form);
  const outcome = await writeProjectConsent(token, project, false, TRANSFER_NOTICE_VERSION);
  redirect(afterProjectWrite(project, "withdraw", outcome));
}
