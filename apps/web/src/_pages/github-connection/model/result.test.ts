import assert from "node:assert/strict";
import { test } from "node:test";
import { NOT_INSTALLED, RESULT_VIEWS, canonicalPath, pathFor, readIntegration, readResult, viewFor } from "./result.ts";

test("reads only the fixed result codes", () => {
  for (const code of Object.keys(RESULT_VIEWS)) {
    assert.equal(readResult(code), code);
  }
  for (const bad of [undefined, "", "CONNECTED", "connected ", "12345", "<script>", ["connected"]]) {
    assert.equal(readResult(bad), null, String(bad));
  }
});

test("syncing offers a reconnect link, not a reinstall", () => {
  const view = viewFor("syncing");
  assert.equal(view.action, null);
  assert.equal(view.reconnect, "다시 확인");
  assert.equal(view.tone, "status");
  assert.equal(readResult("syncing"), "syncing");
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

test("keeps a well-formed integration id only with a connected result", () => {
  const id = "0b9e1d7a-2c3f-4e5a-9b8c-1d2e3f4a5b6c";
  assert.equal(readIntegration("connected", id), id);
  assert.equal(readIntegration("pending", id), null);
  assert.equal(readIntegration("connected", "123"), null);
  assert.equal(canonicalPath({ result: "connected", integration: id }), null);
  assert.equal(
    canonicalPath({ result: "connected", integration: id, installation_id: "9" }),
    `/connect/github?result=connected&integration=${id}`,
  );
  assert.equal(canonicalPath({ result: "pending", integration: id }), "/connect/github?result=pending");
  assert.equal(canonicalPath({ result: "connected", integration: "x" }), "/connect/github?result=connected");
});
