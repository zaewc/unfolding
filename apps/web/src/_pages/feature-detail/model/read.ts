import { apiOrigin, cookieHeader, isSessionToken, isUuid } from "@/shared/api";
import { fetchFlow, type FlowRead } from "./flow-api";

const FEATURE_ID = /^feature:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** Malformed ids and a bad `snapshot` are answered here as not-found, like the server's uniform 404. */
export function readFeatureDetail(token: string | undefined, projectId: string, featureId: string, snapshot?: string): Promise<FlowRead> {
  if (!isSessionToken(token)) {return Promise.resolve({ kind: "signed-out" });}
  try {
    featureId = decodeURIComponent(featureId);
  } catch {
    return Promise.resolve({ kind: "not-found" });
  }
  if (!isUuid(projectId) || !FEATURE_ID.test(featureId) || (snapshot !== undefined && !isUuid(snapshot))) {
    return Promise.resolve({ kind: "not-found" });
  }
  const query = snapshot ? `?snapshot=${snapshot}` : "";
  const path = `/projects/${projectId}/features/${encodeURIComponent(featureId)}/flow${query}`;
  return fetchFlow(`${apiOrigin()}${path}`, cookieHeader(token), projectId, featureId);
}
