"use server";

import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { TRANSFER_NOTICE_VERSION } from "@/entities/transfer-notice";
import { createProject, isSessionToken, isUuid, SESSION_COOKIE } from "@/shared/api";
import { afterCreation, parseSelection, selectionPath } from "./selection";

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
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  if (!isSessionToken(token)) {
    redirect("/connect/github");
  }
  redirect(afterCreation(selection.integrationId, await createProject(token, selection)));
}
