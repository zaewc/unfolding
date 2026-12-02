"use server";

import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { isSessionToken, SESSION_COOKIE, startInstall } from "@/shared/api";
import { destination } from "./destination";

// The API owns the install URL and the one-use state; this action only forwards the
// session and follows a GitHub redirect. Failures come back as fixed result codes.
export async function install(): Promise<void> {
  const jar = await cookies();
  const token = jar.get(SESSION_COOKIE)?.value;
  redirect(destination(isSessionToken(token) ? await startInstall(token) : "no-session"));
}
