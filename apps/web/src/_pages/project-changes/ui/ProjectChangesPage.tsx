import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { readSession, SESSION_COOKIE } from "@/shared/api";
import { ChangesState } from "@/widgets/project-changes-state";
import { readChanges } from "../model/changes";

export async function ProjectChangesPage() {
  const jar = await cookies();
  const session = await readSession(jar.get(SESSION_COOKIE)?.value);
  switch (session.kind) {
    case "signed-out": redirect("/");
    case "unavailable": return <ChangesState state="error" />;
    case "signed-in": break;
  }
  const result = await readChanges();
  return <ChangesState state={result.kind} />;
}
