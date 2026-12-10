// What the atlas does and says when a URL names a target the snapshot no longer has (stale link,
// Back/Forward). Same rule as _pages/project-overview/model/view.ts resolveContext.

/**
 * #441: a missing focus returns to the nearest remaining parent, the last trail entry the snapshot
 * still has; the full feature scope (null) only when no ancestor remains.
 */
export function recoverFocus(focus: string | null, trail: readonly string[], has: (id: string) => boolean) {
  const kept = trail.filter(has);
  if (focus === null || has(focus)) {
    return { focus, trail: kept, missing: false };
  }
  return { focus: kept.at(-1) ?? null, trail: kept.slice(0, -1), missing: true };
}

/** `parent` is the name of the scope a missing focus returned to; omit it for the full feature scope. */
export function missingNotice(selMissing: boolean, focusMissing: boolean, parent?: string): string {
  if (focusMissing) {
    return parent === undefined
      ? "요청한 대상이 이 snapshot에 없어 전체 기능 범위로 돌아왔습니다."
      : `요청한 대상이 이 snapshot에 없어 가장 가까운 남은 상위 범위 '${parent}'로 돌아왔습니다.`;
  }
  return selMissing ? "요청한 선택 대상이 이 snapshot에 없어 선택을 해제했습니다." : "";
}
