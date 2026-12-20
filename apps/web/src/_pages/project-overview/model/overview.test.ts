import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { readOverview as read } from "./overview.ts";

// Synthetic contract-shaped data only.
const id = "11111111-2222-4333-8444-555555555555";
const base = `http://api.test:9/projects/${id}`;
const sha = "9c1e".padEnd(40, "0");
const snapshot = "22222222-2222-4333-8444-555555555555";
const project = { branch: "main", generation: 4 };
const login = { id: "login", kind: "feature", name: "로그인", summary: "", evidence: "direct", references: 3 };
const state = { id: "react.state", kind: "module", name: "react.state", summary: "", evidence: "insufficient", references: 0 };
const edge = { from: "login", to: "react.state", relation: "learns", verified: false };
const overview = {
  contract_version: 1, project_id: id, generation: 4, display_name: null,
  snapshot_id: snapshot, target_sha: sha, coverage: "partial", nodes: [login, state], edges: [edge],
};
const mod = { concept: "react.state", role: "evidenced", prerequisites: [], links: { features: ["login"], technologies: [] } };
const paths = {
  contract_version: 1, project_id: id, generation: 4, snapshot_id: snapshot, target_sha: sha,
  paths: [{ kind: "feature", subject: "login", catalog_version: 1, modules: [mod] }],
  progress: { completed_concepts: [], needs_reverification: [] },
};
const unpublished = { snapshot_id: null, target_sha: null };

const json = (value: unknown, status = 200) =>
  new Response(JSON.stringify(value), { status, headers: { "content-type": "application/json" } });

type Access = Awaited<ReturnType<Parameters<typeof read>[4]>>;
let reread: () => Promise<Access> = () => Promise.reject(new Error("no stub"));
const readOverview = (b: string, c: string, i: string, p: typeof project) => read(b, c, i, p, reread);
const active = (generation = 4): Access => ({ kind: "active", branch: "main", generation });

/** Routes by path; each handler gets the attempt number so a retry can answer differently. */
function stub(answer: { overview: (n: number) => Response; paths: (n: number) => Response; project?: () => Access }) {
  const count = { overview: 0, paths: 0, project: 0 };
  mock.method(globalThis, "fetch", (input: string) => {
    const key = input.endsWith("/overview") ? "overview" : "paths";
    return Promise.resolve(answer[key](count[key]++));
  });
  reread = () => {
    count.project++;
    return Promise.resolve((answer.project ?? active)());
  };
  return count;
}

afterEach(() => {
  mock.restoreAll();
});

describe("readOverview", () => {
  it("joins one snapshot and falls back to the fixed label while display_name is null", async () => {
    stub({ overview: () => json(overview), paths: () => json(paths) });
    assert.deepEqual(await readOverview(base, "c", id, project), {
      kind: "ready",
      view: {
        project: { id, name: "프로젝트", branch: "main", snapshotId: snapshot, targetSha: sha },
        coverage: "partial",
        nodes: [login, state],
        edges: [edge],
        paths: [{ kind: "feature", subject: "login", modules: [{ concept: "react.state", role: "evidenced", prerequisites: [] }] }],
        completed: [],
      },
    });
  });

  it("shows a stored display name", async () => {
    stub({ overview: () => json({ ...overview, display_name: "octo/app" }), paths: () => json(paths) });
    const result = await readOverview(base, "c", id, project);
    assert.equal(result.kind === "ready" && result.view.project.name, "octo/app");
  });

  it("is empty when neither read has a published snapshot", async () => {
    stub({
      overview: () => json({ ...overview, ...unpublished, coverage: null, nodes: [], edges: [] }),
      paths: () => json({ ...paths, ...unpublished, paths: [] }),
    });
    assert.deepEqual(await readOverview(base, "c", id, project), { kind: "empty" });
  });

  it("reads again when the two reads straddle a publish, and uses the matching pair", async () => {
    const count = stub({
      overview: () => json(overview),
      paths: (n) => json(n === 0 ? { ...paths, snapshot_id: "33333333-2222-4333-8444-555555555555" } : paths),
    });
    assert.equal((await readOverview(base, "c", id, project)).kind, "ready");
    assert.deepEqual(count, { overview: 2, paths: 2, project: 1 });
  });

  const mismatches: [string, () => Response, () => Response, typeof project][] = [
    ["another snapshot", () => json(overview), () => json({ ...paths, snapshot_id: "33333333-2222-4333-8444-555555555555" }), project],
    ["another target SHA", () => json(overview), () => json({ ...paths, target_sha: "a".repeat(40) }), project],
    ["a generation the Project never reaches", () => json({ ...overview, generation: 5 }), () => json({ ...paths, generation: 5 }), project],
    ["one published and one not", () => json(overview), () => json({ ...paths, ...unpublished, paths: [] }), project],
  ];
  for (const [name, a, b, p] of mismatches) {
    it(`never merges ${name}: it reads twice, then shows the error state`, async () => {
      const count = stub({ overview: a, paths: b });
      assert.deepEqual(await readOverview(base, "c", id, p), { kind: "error" });
      assert.deepEqual(count, { overview: 2, paths: 2, project: 1 });
    });
  }

  it("re-reads the Project when its generation moved after the page read it", async () => {
    stub({ overview: () => json({ ...overview, generation: 5 }), paths: () => json({ ...paths, generation: 5 }), project: () => active(5) });
    assert.equal((await readOverview(base, "c", id, project)).kind, "ready");
  });

  it("shows the Project's new state when it changed before the retry", async () => {
    stub({ overview: () => json({ ...overview, generation: 5 }), paths: () => json(paths), project: () => ({ kind: "deleting" }) });
    assert.deepEqual(await readOverview(base, "c", id, project), { kind: "deleting" });
  });

  it("rejects a snapshot_id that is not a UUID", async () => {
    stub({ overview: () => json({ ...overview, snapshot_id: "s-1" }), paths: () => json(paths) });
    assert.deepEqual(await readOverview(base, "c", id, project), { kind: "error" });
  });

  const failures: [number, string, string][] = [
    [400, "invalid_request", "not-found"],
    [401, "unauthorized", "signed-out"],
    [403, "forbidden", "revoked"],
    [404, "not_found", "not-found"],
    [503, "deletion_pending", "deleting"],
    [503, "provider_unavailable", "error"],
    [500, "internal_error", "error"],
  ];
  for (const [status, code, kind] of failures) {
    it(`shows ${kind} for ${status} ${code} from either read`, async () => {
      stub({ overview: () => json({ error: { code } }, status), paths: () => json(paths) });
      assert.deepEqual(await readOverview(base, "c", id, project), { kind });
      stub({ overview: () => json(overview), paths: () => json({ error: { code } }, status) });
      assert.deepEqual(await readOverview(base, "c", id, project), { kind });
    });
  }

  it("shows the error state for an unknown overview shape", async () => {
    stub({ overview: () => json({ ...overview, contract_version: 2 }), paths: () => json(paths) });
    assert.deepEqual(await readOverview(base, "c", id, project), { kind: "error" });
  });
});
