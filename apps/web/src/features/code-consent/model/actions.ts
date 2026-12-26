"use server";

import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { TRANSFER_NOTICE_VERSION } from "@/entities/transfer-notice";
import { grantCodeConsent, isSessionToken, SESSION_COOKIE, withdrawCodeConsent } from "@/shared/api";
import { afterWrite, bothChecked, settingsPath } from "./result";

async function sessionToken(): Promise<string> {
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  return isSessionToken(token) ? token : redirect(settingsPath());
}

export async function grant(form: FormData): Promise<void> {
  const token = await sessionToken();
  if (!bothChecked({ consent: form.get("user-consent"), age: form.get("age") }, TRANSFER_NOTICE_VERSION)) {
    redirect(settingsPath("unchecked"));
  }
  redirect(afterWrite("grant", await grantCodeConsent(token, TRANSFER_NOTICE_VERSION)));
}

export async function withdraw(): Promise<void> {
  const token = await sessionToken();
  redirect(afterWrite("withdraw", await withdrawCodeConsent(token)));
}
