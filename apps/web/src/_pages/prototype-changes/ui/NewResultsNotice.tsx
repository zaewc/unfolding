import Link from "next/link";

// Incremental results never silently replace the current screen
// (spatial-interactions.md 위치·복귀·저장). The Atlas reuses this variant later.
export function NewResultsNotice({ sha, href }: { sha: string; href: string }) {
  return (
    <div
      role="status"
      className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded border border-primary bg-selected px-4 py-3"
    >
      <span className="font-semibold text-text">
        <span aria-hidden="true">↻ </span>새 분석 결과가 있습니다
      </span>
      <span className="text-sm text-text">
        target <code>{sha.slice(0, 7)}</code> · 지금 화면은 바뀌지 않았습니다
      </span>
      <Link href={href} className="font-semibold text-text underline underline-offset-4">
        보기
      </Link>
    </div>
  );
}
