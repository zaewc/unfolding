"use server";

import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { isSessionToken, SESSION_COOKIE } from "@/shared/api";
import { parseOverride } from "./parse";
import { writeOverride } from "./review";

export type DecideResult = "saved" | "invalid" | "error";

/** Action arguments come from the browser; the API re-validates every decision. */
export async function decide(projectId: string, input: unknown): Promise<DecideResult> {
  const override = parseOverride(input);
  if (!override) {
    return "invalid";
  }
  const token = (await cookies()).get(SESSION_COOKIE)?.value;
  if (!isSessionToken(token)) {
    redirect("/");
  }
  const result = await writeOverride(projectId, token, override);
  switch (result.kind) {
    case "signed-out": redirect("/");
    case "review": return "saved";
    case "invalid": return "invalid";
    default: return "error";
  }
}
