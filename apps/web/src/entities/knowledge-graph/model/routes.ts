import { notFound } from "next/navigation";
import { requirePrototype } from "@/shared/prototype";
import { project } from "./fixtures";

export function requireProject(projectId: string) {
  requirePrototype();
  if (projectId !== project.id) {
    notFound();
  }
}

export const atlasHref = (query = "") => `/prototype/projects/${project.id}?snapshot=${project.snapshotId}${query}`;

// D4: lesson entry carries the URL that opened it so the lesson can return there.
export function lessonHref(lessonId: string, snapshotId: string, from: string) {
  const query = new URLSearchParams({ snapshot: snapshotId, from });
  return `/prototype/projects/${project.id}/lesson/${lessonId}?${query}`;
}
