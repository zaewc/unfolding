import assert from "node:assert/strict";
import { test } from "node:test";
import { DASHBOARD_COPY, dashboardFromList, dashboardState } from "./dashboard.ts";

test("only an empty project list is a first visit", () => {
  assert.equal(dashboardFromList({ kind: "listed", projects: [], truncated: false }).kind, "first-visit");
  const project = { id: "11111111-2222-4333-8444-555555555555", access: "blocked" } as const;
  const result = dashboardFromList({ kind: "listed", projects: [project], truncated: true });
  assert.deepEqual(result, { kind: "projects", projects: [project], truncated: true });
});

test("a missing or failed source is never presented as a first visit", () => {
  assert.equal(dashboardFromList({ kind: "missing" }).kind, "not-connected");
  assert.equal(dashboardFromList({ kind: "unavailable" }).kind, "error");
  assert.equal(dashboardFromList({ kind: "signed-out" }).kind, "error");
});

test("first visit means no project; empty means nothing to start yet", () => {
  const facts = { projects: 0, publishedAnalyses: 0, recommendations: 0 };
  assert.equal(dashboardState(facts), "first-visit");
  assert.equal(dashboardState({ ...facts, projects: 1 }), "pending");
  assert.equal(dashboardState({ ...facts, projects: 1, publishedAnalyses: 1 }), "no-recommendation");
  assert.equal(dashboardState({ projects: 1, publishedAnalyses: 1, recommendations: 1 }), "ready");
});

test("every drawn state has a title and body", () => {
  for (const copy of Object.values(DASHBOARD_COPY)) {
    assert.ok(copy.title.length > 0 && copy.body.length > 0);
  }
});
