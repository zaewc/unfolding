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
export async function decide(projectId: string, input: unknown): Promise<DecideResult> {
  if (typeof input !== "object" || input === null) {
    return "invalid";
  }
  const override = input as Partial<Record<keyof Override, unknown>>;
  if (
    typeof override.kind !== "string" || !WIRED.has(override.kind) ||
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
