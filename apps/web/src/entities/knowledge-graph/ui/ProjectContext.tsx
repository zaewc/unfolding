import { Sha } from "@/shared/prototype";
import { project } from "../model/fixtures";

export function ProjectContext({ sha = project.targetSha, branchNote = "" }: { sha?: string; branchNote?: string }) {
  return (
    <>
      <span>
        {project.name} · branch {project.branch}
        {branchNote}
      </span>
      <Sha sha={sha} />
    </>
  );
}
