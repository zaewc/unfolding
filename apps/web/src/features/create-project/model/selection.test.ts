import assert from "node:assert/strict";
import { test } from "node:test";
import { afterCreation, parseSelection, selectionPath } from "./selection.ts";

const integration = "0b9e1d7a-2c3f-4e5a-9b8c-1d2e3f4a5b6c";

test("uses the default branch unless another is typed", () => {
  assert.deepEqual(parseSelection({ integration, repository: "42:main", branch: "" }), {
    integrationId: integration,
    repositoryId: 42,
    branch: "main",
  });
  assert.deepEqual(parseSelection({ integration, repository: "42:main", branch: " release/1.2 " }), {
    integrationId: integration,
    repositoryId: 42,
    branch: "release/1.2",
  });
});

test("rejects malformed selections before calling the API", () => {
  for (const bad of [
    { integration: "nope", repository: "42:main", branch: "" },
    { integration, repository: null, branch: "" },
    { integration, repository: "42", branch: "" },
    { integration, repository: "0:main", branch: "" },
    { integration, repository: "-1:main", branch: "" },
    { integration, repository: "1e3:main", branch: "" },
    { integration, repository: "99999999999999999:main", branch: "" },
    { integration, repository: "42:", branch: "" },
    { integration, repository: "42:main", branch: "has space" },
    { integration, repository: "42:main", branch: "a:b" },
    { integration, repository: "42:main", branch: "x".repeat(256) },
  ]) {
    assert.equal(parseSelection(bad), null, JSON.stringify(bad).slice(0, 80));
  }
});

test("hands a project to the confirmation step and failures back to selection", () => {
  const projectId = "11111111-2222-4333-8444-555555555555";
  for (const kind of ["created", "existing", "reactivated"] as const) {
    assert.equal(
      afterCreation(integration, { kind, projectId }),
      `/connect/github/${integration}/created?project=${projectId}&result=${kind}`,
    );
  }
  assert.equal(afterCreation(integration, { kind: "signed-out" }), "/connect/github");
  for (const kind of ["invalid", "forbidden", "not-found", "deleting", "rate-limited", "unavailable"] as const) {
    assert.equal(afterCreation(integration, { kind }), selectionPath(integration, kind));
  }
  assert.equal(selectionPath(integration), `/connect/github/${integration}`);
});
