// Result codes the API's setup callback redirects back with (proposed in #282).
// Only these fixed codes are read, and they are hints, not proof: anyone can type
// ?result=connected, so the copy never claims a verified connection; installation_id, setup_action, state or any
// other query value is ignored, so nothing from the callback is trusted or shown.
export type ConnectionResult =
  | "connected"
  | "pending"
  | "syncing"
  | "cancelled"
  | "invalid"
  | "app-unavailable"
  | "refused";

const RESULTS: ReadonlySet<string> = new Set<ConnectionResult>([
  "connected",
  "pending",
  "syncing",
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
  /** Label of a link that restarts GitHub's authorization for the remembered installation (#552). */
  reconnect?: string;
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
    body: "GitHub 설치를 마쳤다는 결과로 돌아왔지만 이 화면은 연결을 확인하지 않습니다. 연결 여부는 저장소를 고를 때 서버가 확인합니다.",
    tone: "status",
    action: null,
  },
  pending: {
    title: "조직 관리자 승인을 기다리고 있습니다",
    body: "조직에 설치하려면 관리자 승인이 필요합니다. 승인된 뒤 다시 연결해 주세요.",
    tone: "status",
    action: "다시 연결",
  },
  syncing: {
    title: "GitHub 설치 알림을 아직 받지 못했습니다",
    body: "GitHub에서 설치는 마쳤지만 서버가 설치 알림을 받기 전에 돌아왔습니다. 아무것도 연결하지 않았습니다. 잠시 뒤 '다시 확인'을 눌러 이어서 연결하세요. 앱을 지우고 다시 설치할 필요는 없습니다.",
    tone: "status",
    action: null,
    reconnect: "다시 확인",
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
    body: "서버가 이 화면에서 보낸 요청을 받아들이지 않았습니다. 서버 설정 문제라 다시 시도해도 해결되지 않습니다.",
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
