// What the atlas says when a URL names a target the snapshot no longer has (stale link,
// Back/Forward). Same wording as _pages/project-overview/model/view.ts resolveContext notices.
export function missingNotice(selMissing: boolean, focusMissing: boolean): string {
  if (focusMissing) {
    return "요청한 대상이 이 snapshot에 없어 전체 기능 범위로 돌아왔습니다.";
  }
  return selMissing ? "요청한 선택 대상이 이 snapshot에 없어 선택을 해제했습니다." : "";
}
