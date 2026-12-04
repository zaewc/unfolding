// Result codes the API's setup callback redirects back with (proposed in #282).
// Only these fixed codes are read, and they are hints, not proof: anyone can type
// ?result=connected, so the copy never claims a verified connection; installation_id, setup_action, state or any
// other query value is ignored, so nothing from the callback is trusted or shown.
export type ConnectionResult =
  | "connected"
  | "pending"
  | "cancelled"
  | "invalid"
  | "app-unavailable"
  | "refused";

const RESULTS: ReadonlySet<string> = new Set<ConnectionResult>([
  "connected",
  "pending",
  "cancelled",
  "invalid",
  "app-unavailable",
  "refused",
]);

export function readResult(value: string | string[] | undefined): ConnectionResult | null {
  return typeof value === "string" && RESULTS.has(value) ? (value as ConnectionResult) : null;
}

export interface ResultView {
  title: string;
  body: string;
  /** alert for failures, status for neutral or good news. */
  tone: "alert" | "status";
  /** Label of the install button, or null when retrying cannot help. */
  action: string | null;
}

export const NOT_INSTALLED: ResultView = {
  title: "GitHub 저장소 연결",
  body: "unfolding GitHub App을 내 계정이나 조직에 설치해 연결합니다. 설치할 계정과 저장소 범위는 GitHub 화면에서 고르고, 끝나면 이 화면으로 돌아옵니다. 서버의 연결 기능이 아직 준비되지 않았다면 시작하지 못했다는 안내가 나옵니다.",
  tone: "status",
  action: "GitHub App 설치",
};

export const RESULT_VIEWS: Record<ConnectionResult, ResultView> = {
  connected: {
    title: "설치 결과를 받았습니다",
    body: "이 화면의 결과 표시는 확인용이 아닙니다. 서버는 재인증 callback에서 GitHub 계정과 설치 접근을 확인하고, 저장소를 고를 때 권한을 다시 확인합니다.",
    tone: "status",
    action: null,
  },
  pending: {
    title: "GitHub 설치 확인을 기다리고 있습니다",
    body: "설치 정보가 아직 도착하지 않았거나 조직 관리자 승인이 필요합니다. 설치나 승인이 끝난 뒤 다시 연결해 주세요.",
    tone: "status",
    action: "다시 연결",
  },
  cancelled: {
    title: "설치를 취소해 연결하지 않았습니다",
    body: "설치가 끝나지 않았다는 결과를 받아 연결하지 않았습니다. 준비되면 다시 설치해 주세요.",
    tone: "alert",
    action: "GitHub App 설치",
  },
  invalid: {
    title: "연결 요청을 확인하지 못했습니다",
    body: "설치 창을 오래 열어 두었거나 이미 사용한 요청일 수 있습니다. 처음부터 다시 연결해 주세요.",
    tone: "alert",
    action: "처음부터 다시 연결",
  },
  "app-unavailable": {
    title: "지금은 GitHub 연결을 시작할 수 없습니다",
    body: "서버의 GitHub 연결 기능이 아직 준비되지 않았거나 응답하지 않아 설치를 시작하지 않았습니다. 잠시 뒤 다시 시도해 주세요.",
    tone: "alert",
    action: "다시 시도",
  },
  refused: {
    title: "연결 요청이 거부되었습니다",
    body: "설치가 철회·중지되었거나 현재 GitHub 계정에서 확인되지 않아 연결하지 않았습니다. GitHub 설치 상태와 연결할 계정을 확인해 주세요.",
    tone: "alert",
    action: null,
  },
};

export function viewFor(result: ConnectionResult | null): ResultView {
  return result === null ? NOT_INSTALLED : RESULT_VIEWS[result];
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/**
 * The service Integration id the setup callback may add to a connected result. It
 * only picks the next page; the API re-checks it against the session there.
 */
export function readIntegration(
  result: ConnectionResult | null,
  value: string | string[] | undefined,
): string | null {
  return result === "connected" && typeof value === "string" && UUID.test(value) ? value : null;
}

/** The page URL for a result; used for redirects and for retry links. */
export function pathFor(result: ConnectionResult | null, integration: string | null = null): string {
  if (result === null) {
    return "/connect/github";
  }
  const base = `/connect/github?result=${result}`;
  const id = readIntegration(result, integration ?? undefined);
  return id === null ? base : `${base}&integration=${id}`;
}

/**
 * The canonical URL for a query: null when it already is canonical. Any other key
 * (installation_id, setup_action, state...) or an unknown code is dropped so it
 * never stays in the address bar or history.
 */
export function canonicalPath(query: Record<string, string | string[] | undefined>): string | null {
  const result = readResult(query.result);
  const integration = readIntegration(result, query.integration);
  const canonical = pathFor(result, integration);
  const expected = [result === null ? null : "result", integration === null ? null : "integration"];
  const keys = Object.keys(query).sort();
  const wanted = expected.filter((k) => k !== null).sort();
  return keys.length === wanted.length && keys.every((k, i) => k === wanted[i]) ? null : canonical;
}
