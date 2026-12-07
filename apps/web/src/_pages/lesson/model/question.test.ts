import assert from "node:assert/strict";
import { test } from "node:test";
import { buildAnswer, draftProblem, emptyDraft, move, type QuestionView, toggle } from "./question.ts";

const options = [{ id: "a", text: "A" }, { id: "b", text: "B" }, { id: "c", text: "C" }];
const single: QuestionView = { id: "q1", prompt: "p", type: "multiple_choice", options, multiple: false };
const multi: QuestionView = { ...single, multiple: true };
const blank: QuestionView = { id: "q2", prompt: "p", type: "fill_blank", blanks: 2 };
const order: QuestionView = { id: "q3", prompt: "p", type: "code_order", lines: options };

test("multiple choice answers follow the domain selection rules", () => {
  assert.equal(draftProblem(single, emptyDraft(single)), "incomplete");
  assert.deepEqual(toggle(toggle([], "a", false), "b", false), ["b"]);
  assert.equal(draftProblem(single, ["a", "b"]), "invalid");
  assert.equal(draftProblem(multi, ["a", "a"]), "invalid");
  assert.equal(draftProblem(multi, ["z"]), "invalid");
  assert.deepEqual(toggle(toggle(["a"], "b", true), "a", true), ["b"]);
  assert.deepEqual(buildAnswer(multi, ["a", "c"]), { type: "multiple_choice", selected: ["a", "c"] });
});

test("fill blank answers need every blank filled, whitespace alone counts as empty", () => {
  assert.deepEqual(emptyDraft(blank), ["", ""]);
  assert.equal(draftProblem(blank, ["x", "  "]), "incomplete");
  assert.equal(draftProblem(blank, ["x"]), "incomplete");
  assert.equal(draftProblem(blank, ["x", "y", "z"]), "invalid");
  assert.equal(buildAnswer(blank, ["x", ""]), null);
  assert.deepEqual(buildAnswer(blank, [" x", "y"]), { type: "fill_blank", blanks: [" x", "y"] });
});

test("code order starts from the shown order and moves one line at a time within bounds", () => {
  const start = emptyDraft(order);
  assert.deepEqual(start, ["a", "b", "c"]);
  assert.deepEqual(move(start, 0, -1), start);
  assert.deepEqual(move(start, 2, 1), start);
  assert.deepEqual(move(start, 1, -1), ["b", "a", "c"]);
  assert.equal(draftProblem(order, ["a", "b"]), "incomplete");
  assert.equal(draftProblem(order, ["a", "b", "c", "a"]), "invalid");
  assert.equal(draftProblem(order, ["a", "b", "z"]), "invalid");
  assert.equal(draftProblem(order, ["a", "a", "b"]), "invalid");
  assert.deepEqual(buildAnswer(order, ["c", "a", "b"]), { type: "code_order", order: ["c", "a", "b"] });
});
