import assert from "node:assert/strict";
import { test } from "node:test";
import { destination } from "./destination.ts";

test("follows only the API's GitHub redirect; everything else returns to the page", () => {
  const location = "https://github.com/apps/x/installations/new?state=s";
  assert.equal(destination({ kind: "redirect", location }), location);
  assert.equal(destination("no-session"), "/connect/github");
  assert.equal(destination({ kind: "signed-out" }), "/connect/github");
  assert.equal(destination({ kind: "refused" }), "/connect/github?result=refused");
  assert.equal(destination({ kind: "unavailable" }), "/connect/github?result=app-unavailable");
});
