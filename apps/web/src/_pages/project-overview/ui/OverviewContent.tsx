import Link from "next/link";
import { OVERVIEW_COPY } from "@/widgets/project-overview-state";
import { KIND_LABEL, pathProgress, type ProjectOverviewView } from "../model/view";
import { Atlas } from "./Atlas";

export function OverviewContent({ view, context }: { view: ProjectOverviewView; context: URLSearchParams }) {
  const { project } = view;
  const name = new Map(view.nodes.map((n) => [n.id, n.name]));
  const count = (kind: string) => view.nodes.filter((n) => n.kind === kind).length;
  const done = new Set(view.completed);
  const selHref = (id: string) => {
    const q = new URLSearchParams(context);
    q.set("sel", id);
    return `?${q}`;
  };
  return (
    <main className="max-w-none">
      <h1>{project.name}</h1>
      <dl className="m-0 flex flex-wrap gap-x-5 gap-y-1 text-sm">
        <div className="flex gap-1"><dt>branch</dt><dd className="m-0">{project.branch}</dd></div>
        <div className="flex gap-1"><dt>target SHA</dt><dd className="m-0"><code>{project.targetSha.slice(0, 7)}</code></dd></div>
        <div className="flex gap-1"><dt>분석 대상</dt><dd className="m-0">기능 {count("feature")} · 기술 {count("technology")} · 모듈 {count("module")}</dd></div>
      </dl>
      {view.coverage !== "complete" && (
        <section role="status" aria-labelledby="coverage" className="my-4 border-y border-border bg-surface px-4 py-3">
          <h2 id="coverage" className="text-base">{OVERVIEW_COPY[view.coverage].title}</h2>
          <p className="m-0">{OVERVIEW_COPY[view.coverage].body}</p>
        </section>
      )}
      <Atlas view={view} />
      <section aria-labelledby="paths-title" className="px-4 py-6">
        <h2 id="paths-title">학습 경로</h2>
        {view.paths.length === 0 ? <p>아직 만들어진 학습 경로가 없습니다. 분석 결과 확인을 마친 기능·기술에서 경로가 만들어집니다.</p> : (
          <ul className="m-0 grid list-none gap-3 p-0 md:grid-cols-2">
            {view.paths.map((path) => {
              const p = pathProgress(path.modules, done);
              return (
                <li key={`${path.kind}:${path.subject}`} className="rounded-lg border border-border bg-elevated p-4">
                  <p className="m-0 text-sm">{KIND_LABEL[path.kind]} 경로</p>
                  <h3 className="m-0 text-base">{name.get(path.subject) ?? path.subject}</h3>
                  <label className="mt-2 block text-sm">
                    모듈 {p.total}개 중 {p.completed}개 완료
                    <progress className="block w-full" value={p.completed} max={Math.max(p.total, 1)} />
                  </label>
                  {p.next ? (
                    <p className="m-0 mt-2 text-sm">다음 모듈: <Link href={selHref(p.next)} replace scroll={false}>{name.get(p.next) ?? p.next}</Link></p>
                  ) : <p className="m-0 mt-2 text-sm">{p.total > 0 && p.completed === p.total ? "모든 모듈을 완료했습니다." : "선수 모듈을 먼저 완료해야 합니다."}</p>}
                </li>
              );
            })}
          </ul>
        )}
        <p className="note">진척은 모듈에 기록되어 같은 모듈을 가진 기능·기술 경로에 함께 반영됩니다.</p>
      </section>
    </main>
  );
}
