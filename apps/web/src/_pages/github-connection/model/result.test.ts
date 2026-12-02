import assert from "node:assert/strict";
import { test } from "node:test";
import { NOT_INSTALLED, RESULT_VIEWS, canonicalPath, pathFor, readResult, viewFor } from "./result.ts";

test("reads only the fixed result codes", () => {
  for (const code of Object.keys(RESULT_VIEWS)) {
    assert.equal(readResult(code), code);
  }
  for (const bad of [undefined, "", "CONNECTED", "connected ", "12345", "<script>", ["connected"]]) {
    assert.equal(readResult(bad), null, String(bad));
  }
});

test("no result means not installed yet, with an install action", () => {
  assert.equal(viewFor(null), NOT_INSTALLED);
  assert.notEqual(NOT_INSTALLED.action, null);
});

test("failures are alerts; only unrecoverable or finished states drop the action", () => {
  assert.equal(viewFor("connected").tone, "status");
  assert.equal(viewFor("pending").tone, "status");
  for (const code of ["cancelled", "invalid", "app-unavailable", "refused"] as const) {
    assert.equal(viewFor(code).tone, "alert", code);
  }
  assert.equal(viewFor("connected").action, null);
  assert.equal(viewFor("refused").action, null);
  assert.notEqual(viewFor("app-unavailable").action, null);
});

test("drops callback values and unknown codes from the URL", () => {
  assert.equal(canonicalPath({}), null);
  assert.equal(canonicalPath({ result: "pending" }), null);
  assert.equal(
    canonicalPath({ result: "pending", installation_id: "999", setup_action: "install" }),
    "/connect/github?result=pending",
  );
  assert.equal(canonicalPath({ result: "bogus" }), "/connect/github");
  assert.equal(canonicalPath({ installation_id: "999" }), "/connect/github");
});

test("retry links keep a recognized result", () => {
  assert.equal(pathFor(null), "/connect/github");
  assert.equal(pathFor("pending"), "/connect/github?result=pending");
});
