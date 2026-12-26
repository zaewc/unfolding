"use server";

import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { TRANSFER_NOTICE_VERSION } from "@/entities/transfer-notice";
import { createProject, grantCodeConsent, isSessionToken, isUuid, readCodeConsent, SESSION_COOKIE } from "@/shared/api";
import { afterCreation, parseSelection, parseUserConsent, selectionPath } from "./selection";

// The API is the permission authority: it rejects private repositories before the
// #99/#101 gates and any repository the user cannot access. The disabled radio is only
// a hint, since a form post can carry any id.
export async function create(form: FormData): Promise<void> {
  const integration = form.get("integration");
  const selection = parseSelection(
    {
      integration,
      repository: form.get("repository"),
      branch: form.get("branch"),
      consent: form.get("consent"),
    },
    TRANSFER_NOTICE_VERSION,
  );
  if (selection === null) {
    redirect(isUuid(integration) ? selectionPath(integration, "invalid") : "/connect/github");
  }
  const userConsent = parseUserConsent(
    {
      asked: form.get("user-consent-asked"),
      userConsent: form.get("user-consent"),
      age: form.get("age"),
      projectConsent: form.get("consent"),
    },
    TRANSFER_NOTICE_VERSION,
  );
  if (userConsent === "outdated") {
    redirect(selectionPath(selection.integrationId, "invalid"));
  }
  if (userConsent === "incomplete") {
    redirect(selectionPath(selection.integrationId, "consent-incomplete"));
  }
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  if (!isSessionToken(token)) {
    redirect("/connect/github");
  }
  if (userConsent === "project-only") {
    // Another tab may have saved the user's consent since this page was shown.
    const read = await readCodeConsent(token);
    if (read.kind === "signed-out") {
      redirect("/connect/github");
    }
    if (read.kind !== "ok") {
      redirect(selectionPath(selection.integrationId, "consent-unread"));
    }
    if (!read.consent.granted) {
      redirect(selectionPath(selection.integrationId, "consent-incomplete"));
    }
  }
  // Saved first: the project's own consent is refused without it. If it is not known to be
  // saved, no project is made, so the user never gets one that looks consented.
  if (userConsent === "given") {
    const saved = await grantCodeConsent(token, TRANSFER_NOTICE_VERSION);
    if (saved === "signed-out") {
      redirect("/connect/github");
    }
    if (saved !== "saved") {
      redirect(selectionPath(selection.integrationId, saved === "refused" ? "consent-refused" : "consent-unknown"));
    }
  }
  redirect(
    afterCreation(selection.integrationId, await createProject(token, selection), userConsent === "given"),
  );
}
