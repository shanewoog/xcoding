import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { mock } from "node:test";
import { runInNewContext } from "node:vm";
import ts from "typescript";

const app = await readFile(new URL("../../apps/desktop/src/App.tsx", import.meta.url), "utf8");
const source = ts.createSourceFile("App.tsx", app, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
function findFunctionDeclaration(name) {
  let found = null;
  function search(node) {
    if (found) return;
    if (ts.isFunctionDeclaration(node) && node.name?.text === name) {
      found = node;
      return;
    }
    ts.forEachChild(node, search);
  }
  search(source);
  return found;
}

const effects = [];
function visit(node) {
  if (ts.isCallExpression(node) && node.expression.getText(source) === "useEffect") {
    const dependencies = node.arguments[1];
    if (dependencies && ts.isArrayLiteralExpression(dependencies)
      && dependencies.elements.some((element) => element.getText(source) === "contextUsageOpen")) {
      effects.push(node);
    }
  }
  ts.forEachChild(node, visit);
}
visit(source);
assert.equal(effects.length, 1, "context usage must have an auto-close effect");
assert.deepEqual(effects[0].arguments[1].elements.map((element) => element.getText(source)),
  ["contextUsageOpen"], "streaming updates must not restart the countdown");
assert.ok(app.includes("onClick={() => setContextUsageOpen((open) => !open)}"),
  "clicking the info button must still toggle the popover manually");

const contextUsageStart = app.indexOf("const contextUsage = useMemo");
const contextUsageEnd = app.indexOf("const filteredPluginItems", contextUsageStart);
assert.ok(contextUsageStart >= 0 && contextUsageEnd > contextUsageStart, "context usage calculation should be discoverable");
const contextUsageSource = app.slice(contextUsageStart, contextUsageEnd);
assert.ok(
  app.includes("reportedPromptTokensBySession") &&
    app.includes("payload.type === \"model_call\"") &&
    app.includes("payload.prompt_tokens"),
  "context usage should track provider-reported prompt tokens per session",
);
assert.ok(
  contextUsageSource.includes("reportedPromptTokens") && !contextUsageSource.includes("retainedMessages"),
  "context usage must not grow when older UI history pages are loaded",
);
assert.ok(
  app.includes("context.reportedUsage"),
  "the popover must distinguish provider-reported usage from local estimates",
);

const reportedPromptTokensFn = findFunctionDeclaration("reportedPromptTokensForModel");
assert.ok(reportedPromptTokensFn, "context usage should select reported tokens for the current model");
const reportedPromptTokensForModel = runInNewContext(
  ts.transpileModule(reportedPromptTokensFn.getText(source), {
    compilerOptions: { target: ts.ScriptTarget.ES2022 },
  }).outputText + "\nreportedPromptTokensForModel;",
  {},
);
const reported = {
  session: { model: "deepseek-v4.1-flash", tokens: 447797 },
};
assert.equal(
  reportedPromptTokensForModel(reported, "session", "gpt-6.1-sol"),
  undefined,
  "reported usage from a different model must not be shown",
);
assert.equal(
  reportedPromptTokensForModel(reported, "session", "deepseek-v4.1-flash"),
  447797,
  "reported usage should be reused when switching back to the same model",
);
assert.equal(
  reportedPromptTokensForModel(reported, "session", " DeepSeek-V4.1-Flash "),
  447797,
  "model matching should ignore case and surrounding whitespace",
);
assert.ok(
  app.includes("payload.model") && app.includes("tokens: payload.prompt_tokens"),
  "live model-call events must store the model alongside reported prompt tokens",
);

mock.timers.enable({ apis: ["setTimeout"] });
try {
  const updates = [];
  const runEffect = (open) => runInNewContext(
    "(" + effects[0].arguments[0].getText(source) + ")()",
    {
      contextUsageOpen: open,
      setContextUsageOpen: (value) => updates.push(value),
      window: { setTimeout, clearTimeout },
    },
  );

  assert.equal(runEffect(false), undefined);
  mock.timers.tick(10_000);
  assert.deepEqual(updates, [], "a closed popover must not schedule state updates");

  let cleanup = runEffect(true);
  assert.equal(typeof cleanup, "function", "the timer must have effect cleanup");
  mock.timers.tick(9_999);
  assert.deepEqual(updates, [], "the popover must remain open before ten seconds");
  mock.timers.tick(1);
  assert.deepEqual(updates, [false], "the popover must close at ten seconds");
  cleanup();
  updates.length = 0;

  cleanup = runEffect(true);
  mock.timers.tick(4_000);
  cleanup();
  runEffect(false);
  mock.timers.tick(1_000);
  cleanup = runEffect(true);
  mock.timers.tick(5_000);
  assert.deepEqual(updates, [], "the old timer must not close a reopened popover");
  mock.timers.tick(4_999);
  assert.deepEqual(updates, [], "reopening must start a fresh ten seconds");
  mock.timers.tick(1);
  assert.deepEqual(updates, [false]);
  cleanup();
  updates.length = 0;

  cleanup = runEffect(true);
  cleanup();
  cleanup = runEffect(true);
  mock.timers.tick(10_000);
  assert.deepEqual(updates, [false], "effect replay must not leave duplicate timers");
  cleanup();
  updates.length = 0;

  cleanup = runEffect(true);
  mock.timers.tick(1_000);
  cleanup();
  mock.timers.tick(10_000);
  assert.deepEqual(updates, [], "unmounting must cancel the pending update");
} finally {
  mock.timers.reset();
}

console.log("Desktop context usage regression passed.");
