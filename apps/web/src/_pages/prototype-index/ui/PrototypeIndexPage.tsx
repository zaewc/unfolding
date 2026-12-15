import Link from "next/link";
import { connection } from "next/server";
import { atlasHref, project } from "@/entities/knowledge-graph";
import { ContextBar, requirePrototype } from "@/shared/prototype";

const card = "block rounded-lg border border-border bg-elevated p-4 text-text no-underline hover:bg-selected";

export async function PrototypeIndexPage() {
  // Render per request so the gate reads the runtime env; a prerendered page would keep the build-time result.
  await connection();
  requirePrototype();
  return (
    <>
      <ContextBar />
      <main>
        <h1>프로젝트 선택</h1>
        <ul className="m-0 list-none space-y-3 p-0">
          <li>
            <Link href={atlasHref()} className={card}>
              <strong>{project.name}</strong>
              <span className="block text-sm text-muted">
                branch {project.branch} · target SHA <code>{project.targetSha.slice(0, 7)}</code> · Knowledge Atlas 열기
              </span>
            </Link>
          </li>
        </ul>
        <nav aria-label="다른 화면" className="mt-6 flex flex-wrap gap-x-6 gap-y-2">
          <Link className="text-primary underline" href="/prototype/dashboard">
            오늘의 학습(대시보드)
          </Link>
          <Link className="text-primary underline" href={`/prototype/projects/${project.id}/changes?snapshot=${project.snapshotId}`}>
            변경 기록
          </Link>
          <Link className="text-primary underline" href="/prototype/timeline">
            경험 시간축(Experience Timeline)
          </Link>
          <Link className="text-primary underline" href="/prototype/analysis-review">
            분석 결과 확인 입력(이름·병합·잘못됨)
          </Link>
        </nav>
      </main>
    </>
  );
}
