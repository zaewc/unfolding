import assert from "node:assert/strict";
import { test } from "node:test";
import { DASHBOARD_COPY, dashboardState, readDashboard } from "./dashboard.ts";

test("an unavailable data source is not presented as a first visit", async () => {
  const result = await readDashboard();
  assert.equal(result.kind, "not-connected");
  assert.notEqual(result.kind, "first-visit");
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
