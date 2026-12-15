"use server";

import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import type { Override } from "@/entities/analysis-review";
import { isSessionToken, SESSION_COOKIE } from "@/shared/api";
import { writeOverride } from "./review";

export type DecideResult = "saved" | "invalid" | "error";

// ponytail: rename, merge and wrong need input UI first; they are refused here until that follow-up.
const WIRED = new Set(["accept", "hide", "restore"]);

/** Action arguments come from the browser; the API re-validates every decision. */
export async function decide(projectId: string, override: Override): Promise<DecideResult> {
  if (
    typeof override !== "object" || override === null || !WIRED.has(override.kind) ||
    typeof override.targetId !== "string" || typeof override.seenName !== "string"
  ) {
    return "invalid";
  }
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  if (!isSessionToken(token)) {
    redirect("/");
  }
  const result = await writeOverride(projectId, token, {
    targetId: override.targetId,
    seenName: override.seenName,
    kind: override.kind as "accept" | "hide" | "restore",
  });
  switch (result.kind) {
    case "signed-out": redirect("/");
    case "review": return "saved";
    case "invalid": return "invalid";
    default: return "error";
  }
}
