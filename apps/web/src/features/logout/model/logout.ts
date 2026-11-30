"use server";

import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { endSession, isSessionToken, SESSION_COOKIE } from "@/shared/api";

export async function logout(): Promise<void> {
  const jar = await cookies();
  const token = jar.get(SESSION_COOKIE)?.value;
  // Forget the cookie only after the API confirmed the session ended: otherwise
  // the browser would look signed out while the session is still valid.
  if (isSessionToken(token)) {
    const outcome = await endSession(token);
    if (outcome === "refused") {
      redirect("/?notice=logout-refused");
    }
    if (outcome === "unavailable") {
      redirect("/?notice=logout-failed");
    }
  }
  jar.delete(SESSION_COOKIE);
  redirect("/");
}
