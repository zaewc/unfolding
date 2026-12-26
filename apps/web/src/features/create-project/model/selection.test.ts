import assert from "node:assert/strict";
import { test } from "node:test";
import { afterCreation, parseSelection as parse, parseUserConsent, selectionPath } from "./selection.ts";

const CURRENT_NOTICE = 7;
const parseSelection = (input: Parameters<typeof parse>[0]) => parse(input, CURRENT_NOTICE);
const integration = "0b9e1d7a-2c3f-4e5a-9b8c-1d2e3f4a5b6c";

test("uses the default branch unless another is typed", () => {
  assert.deepEqual(parseSelection({ integration, repository: "42:main", branch: "", consent: null }), {
    integrationId: integration,
    repositoryId: 42,
    branch: "main",
    noticeVersion: null,
  });
  assert.deepEqual(parseSelection({ integration, repository: "42:main", branch: " release/1.2 ", consent: null }), {
    integrationId: integration,
    repositoryId: 42,
    branch: "release/1.2",
    noticeVersion: null,
  });
});

test("rejects malformed selections before calling the API", () => {
  for (const bad of [
    { integration: "nope", repository: "42:main", branch: "", consent: null },
    { integration, repository: null, branch: "", consent: null },
    { integration, repository: "42", branch: "", consent: null },
    { integration, repository: "0:main", branch: "", consent: null },
    { integration, repository: "-1:main", branch: "", consent: null },
    { integration, repository: "1e3:main", branch: "", consent: null },
    { integration, repository: "99999999999999999:main", branch: "", consent: null },
    { integration, repository: "42:", branch: "", consent: null },
    { integration, repository: "42:main", branch: "has space", consent: null },
    { integration, repository: "42:main", branch: "a:b", consent: null },
    { integration, repository: "42:main", branch: "x".repeat(256), consent: null },
  ]) {
    assert.equal(parseSelection(bad), null, JSON.stringify(bad).slice(0, 80));
  }
});

test("carries a consent only for the notice version that is current", () => {
  const form = { integration, repository: "42:main", branch: "" };
  assert.equal(parseSelection({ ...form, consent: null })?.noticeVersion, null);
  assert.equal(
    parseSelection({ ...form, consent: String(CURRENT_NOTICE) })?.noticeVersion,
    CURRENT_NOTICE,
  );
  for (const [index, consent] of [
    String(CURRENT_NOTICE - 1),
    String(CURRENT_NOTICE + 1),
    `${String(CURRENT_NOTICE)}.0`,
    ` ${String(CURRENT_NOTICE)}`,
    "",
    "on",
    undefined,
  ].entries()) {
    assert.equal(parseSelection({ ...form, consent }), null, `consent ${String(index)}`);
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
  for (const kind of ["consent-required", "invalid", "forbidden", "not-found", "deleting", "rate-limited", "unavailable"] as const) {
    assert.equal(afterCreation(integration, { kind }), selectionPath(integration, kind));
  }
  assert.equal(
    afterCreation(integration, { kind: "forbidden" }, true),
    `/connect/github/${integration}?error=forbidden&consent=saved`,
  );
  assert.equal(selectionPath(integration), `/connect/github/${integration}`);
});

test("takes the user's consent only with everything a transfer needs", () => {
  const now = String(CURRENT_NOTICE);
  const cases: [Partial<Parameters<typeof parseUserConsent>[0]>, ReturnType<typeof parseUserConsent>][] = [
    [{}, "none"],
    [{ asked: "yes" }, "none"],
    // Already consented: the two boxes were not on the screen.
    [{ projectConsent: now }, "none"],
    [{ asked: "yes", projectConsent: now }, "project-only"],
    [{ asked: "yes", userConsent: now }, "incomplete"],
    [{ asked: "yes", age: "yes" }, "incomplete"],
    [{ asked: "yes", userConsent: now, projectConsent: now }, "incomplete"],
    // The user's own consent alone is a complete choice; this project just sends nothing.
    [{ asked: "yes", userConsent: now, age: "yes" }, "given"],
    [{ asked: "yes", userConsent: now, age: "yes", projectConsent: now }, "given"],
    [{ asked: "yes", userConsent: "6", age: "yes" }, "outdated"],
  ];
  for (const [form, want] of cases) {
    const input = { asked: null, userConsent: null, age: null, projectConsent: null, ...form };
    assert.equal(parseUserConsent(input, CURRENT_NOTICE), want, JSON.stringify(form));
  }
});
