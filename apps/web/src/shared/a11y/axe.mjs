// Automated accessibility check (axe-core in a real Chrome) for every screen
// state, in light and dark, desktop and 390px, plus a keyboard pass (Tab reaches
// something, and every focused element shows a focus outline). Needs a production build
// (`pnpm build:web`) and an installed Chrome (or CHROME_PATH). A fake API stands
// in for the real one so every state can be reached. Exit code 1 on any violation.
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import AxeBuilder from "@axe-core/playwright";
import { chromium } from "playwright-core";

const WEB_PORT = 3111;
const API_PORT = 3112;
const WEB = `http://127.0.0.1:${WEB_PORT}`;
const TAGS = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"];

const REVIEW_PROJECT = "00000000-0000-4000-8000-0000000000aa";
const REVIEW_PATH = `/projects/${REVIEW_PROJECT}/analysis/review`;
const REVIEW_CANDIDATES = [
  { id: "f-login", kind: "feature", name: "로그인", evidence: "direct", references: 6 },
  { id: "f-session", kind: "feature", name: "세션 유지", evidence: "partial", references: 3 },
  { id: "t-pg", kind: "technology", name: "pg 드라이버", evidence: "direct", references: 4 },
  { id: "t-redis", kind: "technology", name: "Redis", evidence: "insufficient", references: 0 },
];
// Review decisions live here so the flow check can save and see them again after a refresh.
const reviewOverrides = [];
const reviewBody = () => JSON.stringify({
  contract_version: 1, snapshot_id: "s-1", target_sha: "4f2c9a1e7b3d5c6a8e0f1b2c3d4e5f6a7b8c9d0e",
  candidates: REVIEW_CANDIDATES, overrides: reviewOverrides,
});

// Synthetic project overview (contracts/project-overview.md) joined with its learning paths.
const OVERVIEW_SNAPSHOT = { snapshot_id: "00000000-0000-4000-8000-0000000000bb", target_sha: "4f2c9a1e7b3d5c6a8e0f1b2c3d4e5f6a7b8c9d0e" };
const overviewBody = () => JSON.stringify({
  contract_version: 1, project_id: REVIEW_PROJECT, generation: 1, display_name: null, ...OVERVIEW_SNAPSHOT, coverage: "partial",
  nodes: [
    ...REVIEW_CANDIDATES.map((c) => ({ ...c, summary: "" })),
    { id: "http.session", kind: "module", name: "http.session", summary: "", evidence: "insufficient", references: 0 },
  ],
  edges: [{ from: "f-login", to: "http.session", relation: "learns", verified: false }],
});
const pathsBody = () => JSON.stringify({
  contract_version: 1, project_id: REVIEW_PROJECT, generation: 1, ...OVERVIEW_SNAPSHOT,
  paths: [{
    kind: "feature", subject: "f-login", catalog_version: 1,
    modules: [{ concept: "http.session", role: "evidenced", prerequisites: [], links: { features: ["f-login"], technologies: [] } }],
  }],
  progress: { completed_concepts: [], needs_reverification: [] },
});

// The user's code transfer consent (crates/app/src/consent.rs). good-token's changes in the flow check.
const codeConsents = {
  "good-token": { granted: false, available: true, notice_version: null },
  "linked-token": { granted: true, available: true, notice_version: 4 },
  "noinstall-token": { granted: false, available: false, notice_version: null },
  // Consented to an older notice, then the switch went off. The flow check withdraws it.
  "off-token": { granted: true, available: false, notice_version: 2 },
};
const consentsBody = (token) => {
  const code = codeConsents[token];
  return JSON.stringify({ generation: 0, items: [{ item: "ai_code", ...code, usable: code.granted && code.available }] });
};

/** Withdrawals from long-token, whose consent state can never be read. */
const unreadWithdrawals = [];
// The project's own consent; user_consent_usable follows codeConsents. off-token's project is suspended.
const CONSENT_PATH = `/projects/${REVIEW_PROJECT}/consent`;
const projectConsents = { "good-token": null, "linked-token": 4, "noinstall-token": null, "off-token": 2 };
const projectConsentBody = (token) => JSON.stringify({
  granted: projectConsents[token] !== null, notice_version: projectConsents[token],
  user_consent_usable: codeConsents[token].granted && codeConsents[token].available,
});

const INTEGRATION = "0b6e3a52-7c1d-4a39-9b1f-1d2c3e4f5a6b";
const SELECT_PATH = `/connect/github/${INTEGRATION}`;
// Bodies of POST /projects, in order.
const createdProjects = [];

const SCENES = [
  { name: "signed-out", path: "/" },
  { name: "login-cancelled", path: "/?login=cancelled" },
  { name: "login-invalid", path: "/?login=invalid" },
  { name: "login-rejected", path: "/?login=rejected" },
  { name: "login-unavailable", path: "/?login=unavailable" },
  { name: "dashboard", path: "/", cookie: "good-token" },
  { name: "dashboard-long-name", path: "/", cookie: "long-token" },
  { name: "dashboard-logout-failed", path: "/?notice=logout-failed", cookie: "good-token" },
  { name: "dashboard-logout-refused", path: "/?notice=logout-refused", cookie: "good-token" },
  { name: "api-unavailable", path: "/", cookie: "boom-token" },
  { name: "connect-signed-out", path: "/connect/github" },
  { name: "connect-api-unavailable", path: "/connect/github", cookie: "boom-token" },
  { name: "connect-not-installed", path: "/connect/github", cookie: "good-token" },
  { name: "connect-linked", path: "/connect/github", cookie: "linked-token" },
  { name: "connect-pending", path: "/connect/github?result=pending", cookie: "good-token" },
  { name: "connect-syncing", path: "/connect/github?result=syncing", cookie: "good-token" },
  { name: "connect-cancelled", path: "/connect/github?result=cancelled", cookie: "good-token" },
  { name: "connect-invalid", path: "/connect/github?result=invalid", cookie: "good-token" },
  { name: "connect-app-unavailable", path: "/connect/github?result=app-unavailable", cookie: "good-token" },
  { name: "connect-refused", path: "/connect/github?result=refused", cookie: "good-token" },
  { name: "settings-signed-out", path: "/settings" },
  { name: "settings-unavailable", path: "/settings", cookie: "long-token" },
  { name: "settings-open", path: "/settings", cookie: "good-token" },
  { name: "settings-unchecked", path: "/settings?result=unchecked", cookie: "good-token" },
  { name: "settings-granted", path: "/settings?result=granted", cookie: "linked-token" },
  { name: "settings-switch-off", path: "/settings", cookie: "noinstall-token" },
  { name: "settings-granted-switch-off", path: "/settings", cookie: "off-token" },
  { name: "repositories-consent-open", path: SELECT_PATH, cookie: "good-token" },
  { name: "repositories-consent-incomplete", path: `${SELECT_PATH}?error=consent-incomplete`, cookie: "good-token" },
  { name: "repositories-consented", path: SELECT_PATH, cookie: "linked-token" },
  { name: "repositories-consent-saved", path: `${SELECT_PATH}?error=forbidden&consent=saved`, cookie: "linked-token" },
  { name: "repositories-consent-unread", path: SELECT_PATH, cookie: "long-token" },
  { name: "repositories-switch-off", path: SELECT_PATH, cookie: "noinstall-token" },
  { name: "project-consent-signed-out", path: CONSENT_PATH },
  { name: "project-consent-unavailable", path: CONSENT_PATH, cookie: "long-token" },
  { name: "project-consent-needs-user", path: CONSENT_PATH, cookie: "good-token" },
  { name: "project-consent-no-access", path: `${CONSENT_PATH}?result=no-access`, cookie: "good-token" },
  { name: "project-consent-granted", path: `${CONSENT_PATH}?result=granted`, cookie: "linked-token" },
  { name: "project-consent-suspended", path: CONSENT_PATH, cookie: "off-token" },
  { name: "review", path: REVIEW_PATH, cookie: "good-token" },
  { name: "project-overview", path: `/projects/${REVIEW_PROJECT}`, cookie: "good-token" },
  { name: "connect-connected", path: "/connect/github?result=connected", cookie: "good-token" },
  {
    name: "connect-connected-integration",
    path: "/connect/github?result=connected&integration=0b6e3a52-7c1d-4a39-9b1f-1d2c3e4f5a6b",
    cookie: "good-token",
  },
];
const MODES = ["light", "dark"];
const VIEWPORTS = [
  { width: 1280, height: 800 },
  { width: 390, height: 800 },
];

const INSTALL_URL = "https://github.com/apps/unfolding-fixture/installations/new?state=fixture-state";

const write = (text) => process.stdout.write(`${text}\n`);

function cookieOf(request) {
  const header = request.headers.cookie ?? "";
  const part = header.split(";").find((item) => item.trim().startsWith("unfolding_session="));
  return part?.split("=")[1]?.trim();
}

function startFakeApi() {
  const sessions = {
    "good-token": { user_id: "u-1", login: "zaewc" },
    "linked-token": { user_id: "u-4", login: "zaewc" },
    "noinstall-token": { user_id: "u-3", login: "zaewc" },
    "off-token": { user_id: "u-5", login: "zaewc" },
    "long-token": {
      user_id: "u-2",
      login: "a-very-long-github-user-name-that-must-wrap-or-truncate-without-breaking-the-layout",
    },
  };
  const server = createServer((request, response) => {
    const token = cookieOf(request);
    const session = token === undefined ? undefined : sessions[token];
    if (request.url === "/integrations/github/install" && request.method === "POST") {
      // Mirrors the API: a session gets a 303 to GitHub's install page.
      if (session === undefined) {
        response.writeHead(401).end();
      } else if (token === "noinstall-token") {
        response.writeHead(503).end();
      } else {
        response.writeHead(303, { location: INSTALL_URL }).end();
      }
    } else if (token === "linked-token" && request.url === "/integrations/github") {
      response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({
        integrations: [{
          integration_id: "0b6e3a52-7c1d-4a39-9b1f-1d2c3e4f5a6b", status: "active",
          installation_status: "active", account_type: "User", repository_selection: "selected",
        }],
      }));
    } else if (request.url === `/projects/${REVIEW_PROJECT}/code-transfer-consent` && projectConsents[token] !== undefined) {
      if (request.method === "GET") {
        response.writeHead(200, { "content-type": "application/json" }).end(projectConsentBody(token));
        return;
      }
      let raw = "";
      request.on("data", (chunk) => { raw += chunk; });
      request.on("end", () => {
        const body = JSON.parse(raw);
        projectConsents[token] = body.granted ? body.notice_version : null;
        response.writeHead(204).end();
      });
    } else if (token === "off-token" && request.url === `/projects/${REVIEW_PROJECT}`) {
      response.writeHead(403, { "content-type": "application/json" }).end(JSON.stringify({ error: { code: "forbidden" } }));
    } else if (session !== undefined && request.url === `/projects/${REVIEW_PROJECT}/code-transfer-consent`) {
      if (request.method === "POST") {
        unreadWithdrawals.push("project");
      }
      response.writeHead(500).end();
    } else if (session !== undefined && request.url === `/projects/${REVIEW_PROJECT}`) {
      response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({
        project_id: REVIEW_PROJECT, repository_id: 1, branch: "main", generation: 1, connection_state: "active",
      }));
    } else if (session !== undefined && request.url === `/projects/${REVIEW_PROJECT}/overview`) {
      response.writeHead(200, { "content-type": "application/json" }).end(overviewBody());
    } else if (session !== undefined && request.url === `/projects/${REVIEW_PROJECT}/learning-paths`) {
      response.writeHead(200, { "content-type": "application/json" }).end(pathsBody());
    } else if (session !== undefined && request.url === `/projects/${REVIEW_PROJECT}/analysis-review` && request.method === "GET") {
      response.writeHead(200, { "content-type": "application/json" }).end(reviewBody());
    } else if (session !== undefined && request.url === `/projects/${REVIEW_PROJECT}/analysis-review/overrides` && request.method === "POST") {
      let raw = "";
      request.on("data", (chunk) => { raw += chunk; });
      request.on("end", () => {
        const body = JSON.parse(raw);
        // A note containing REFUSE stands in for any validation the server refuses without a reason.
        if (body.decision?.note?.includes("REFUSE")) {
          response.writeHead(400, { "content-type": "application/json" }).end("{}");
          return;
        }
        reviewOverrides.push(body);
        response.writeHead(200, { "content-type": "application/json" }).end(reviewBody());
      });
    } else if (session !== undefined && request.url === `/integrations/github/${INTEGRATION}/repositories`) {
      response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({
        repositories: [{ id: 1, name: "synthetic", private: false, default_branch: "main" }],
        next_cursor: null, complete: true, stale: false,
      }));
    } else if (session !== undefined && request.url === "/projects" && request.method === "POST") {
      let raw = "";
      request.on("data", (chunk) => { raw += chunk; });
      request.on("end", () => {
        createdProjects.push(JSON.parse(raw));
        response.writeHead(201, { "content-type": "application/json" }).end(JSON.stringify({
          project_id: REVIEW_PROJECT, repository_id: 1, branch: "main", generation: 1, connection_state: "active",
        }));
      });
    } else if (request.url === "/consents" && codeConsents[token] !== undefined) {
      response.writeHead(200, { "content-type": "application/json" }).end(consentsBody(token));
    } else if (request.url === "/consents" && session !== undefined) {
      response.writeHead(500).end();
    } else if (request.url === "/consents/ai_code/grant" && request.method === "POST" && session !== undefined) {
      let raw = "";
      request.on("data", (chunk) => { raw += chunk; });
      request.on("end", () => {
        const body = JSON.parse(raw);
        if (body.age_14_plus_confirmed !== true || !codeConsents[token].available) {
          response.writeHead(400, { "content-type": "application/json" }).end("{}");
          return;
        }
        Object.assign(codeConsents[token], { granted: true, notice_version: body.notice_version });
        response.writeHead(200, { "content-type": "application/json" }).end(consentsBody(token));
      });
    } else if (request.url === "/consents/ai_code/withdraw" && request.method === "POST" && session !== undefined) {
      if (codeConsents[token] === undefined) {
        unreadWithdrawals.push("user");
        response.writeHead(403, { "content-type": "application/json" }).end("{}");
        return;
      }
      codeConsents[token].granted = false;
      response.writeHead(200, { "content-type": "application/json" }).end(consentsBody(token));
    } else if (request.url === "/auth/session" && token === "boom-token") {
      response.writeHead(500).end();
    } else if (request.url === "/auth/session" && session !== undefined) {
      response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify(session));
    } else {
      response.writeHead(401, { "content-type": "application/json" }).end("{}");
    }
  });
  return new Promise((resolve) => server.listen(API_PORT, "127.0.0.1", () => resolve(server)));
}

async function startWeb() {
  const child = spawn("pnpm", ["exec", "next", "start", "-p", String(WEB_PORT), "--hostname", "127.0.0.1"], {
    env: {
      ...process.env,
      UNFOLDING_API_ORIGIN: `http://127.0.0.1:${API_PORT}`,
      UNFOLDING_WEB_ORIGIN: WEB,
    },
    stdio: "ignore",
  });
  for (let attempt = 0; attempt < 60; attempt += 1) {
    try {
      await fetch(WEB);
      return child;
    } catch {
      await new Promise((resolve) => setTimeout(resolve, 500));
    }
  }
  child.kill();
  throw new Error("web server did not start (run `pnpm build:web` first)");
}

/** Presses Tab until focus leaves the page; reports stops and elements without an outline. */
async function tabThrough(page) {
  let stops = 0;
  const withoutOutline = [];
  for (let press = 0; press < 12; press += 1) {
    await page.keyboard.press("Tab");
    const state = await page.evaluate(() => {
      const element = document.activeElement;
      if (element === null || element === document.body) {
        return null;
      }
      const style = getComputedStyle(element);
      return {
        label: `${element.tagName.toLowerCase()}${element.className ? `.${String(element.className).split(" ")[0]}` : ""}`,
        outlined: style.outlineStyle !== "none" && Number.parseFloat(style.outlineWidth) > 0,
      };
    });
    if (state === null) {
      break;
    }
    stops += 1;
    if (!state.outlined) {
      withoutOutline.push(state.label);
    }
  }
  return { stops, withoutOutline };
}

/** Install start and callback hygiene, with GitHub itself stubbed out. Returns the failure count. */
async function connectionFlow(browser) {
  let failed = 0;
  const check = (ok, message) => {
    if (!ok) {
      failed += 1;
      write(`FAIL connection flow: ${message}`);
    }
  };
  const context = await browser.newContext({ viewport: { width: 390, height: 800 } });
  await context.route("https://github.com/**", (route) =>
    route.fulfill({ status: 200, contentType: "text/html", body: "<title>github stub</title>" }),
  );
  await context.addCookies([{ name: "unfolding_session", value: "good-token", url: WEB }]);
  const page = await context.newPage();

  await page.goto(`${WEB}/connect/github`);
  const install = page.getByRole("button", { name: "GitHub App 설치" });
  for (let press = 0; press < 8; press += 1) {
    await page.keyboard.press("Tab");
    if (await install.evaluate((el) => el === document.activeElement)) {
      break;
    }
  }
  check(await install.evaluate((el) => el === document.activeElement), "keyboard never reaches the install button");
  await page.keyboard.press("Enter");
  await page.waitForURL(INSTALL_URL).catch(() => {});
  check(page.url() === INSTALL_URL, `install did not reach the GitHub install URL (got ${page.url()})`);

  await page.goto(`${WEB}/connect/github?result=pending&installation_id=424242&state=secret-state&setup_action=request`);
  check(page.url() === `${WEB}/connect/github?result=pending`, `callback query stayed in the URL (${page.url()})`);
  const text = await page.locator("body").innerText();
  check(!/424242|secret-state/.test(text), "a raw callback value is shown");
  const stored = await page.evaluate(() => JSON.stringify([Object.entries(localStorage), Object.entries(sessionStorage)]));
  check(stored === "[[],[]]", "browser storage is not empty");
  check(!(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), "page scrolls horizontally at 390px");

  await context.clearCookies();
  await context.addCookies([{ name: "unfolding_session", value: "noinstall-token", url: WEB }]);
  await page.goto(`${WEB}/connect/github`);
  await page.getByRole("button", { name: "GitHub App 설치" }).click();
  await page.waitForURL(`${WEB}/connect/github?result=app-unavailable`).catch(() => {});
  check(page.url() === `${WEB}/connect/github?result=app-unavailable`, `unavailable install went to ${page.url()}`);
  check((await page.locator("main [role=alert]").count()) === 1, "unavailable result is not announced as an alert");
  check((await page.getByRole("button", { name: "다시 시도" }).count()) === 1, "no retry after unavailable");
  await context.close();
  return failed;
}

/** Review commands end to end: accept, a refused wrong note, a saved wrong note, and the focus after each. */
async function reviewFlow(browser) {
  let failed = 0;
  const check = (ok, message) => {
    if (!ok) {
      failed += 1;
      write(`FAIL review flow: ${message}`);
    }
  };
  reviewOverrides.length = 0;
  const context = await browser.newContext({ viewport: { width: 390, height: 800 } });
  await context.addCookies([{ name: "unfolding_session", value: "good-token", url: WEB }]);
  const page = await context.newPage();
  await page.goto(`${WEB}${REVIEW_PATH}`);
  check((await page.locator("#review-progress").innerText()).includes("4개 중 0개"), "progress does not start at 0 of 4");

  await page.getByRole("button", { name: "맞아요" }).first().click();
  await page.getByText("맞다고 확인했어요").waitFor({ timeout: 5000 }).catch(() => {});
  check((await page.locator("[role=status]").allInnerTexts()).join(" ").includes("맞다고 확인했어요"), "accept is not announced");
  check((await page.locator("#review-progress").innerText()).includes("1개 확인"), "progress did not move after accept");
  check(await page.evaluate(() => document.activeElement?.id.startsWith("title-") === true), "focus did not land on the changed row");

  await page.locator("[id^=open-wrong-]").first().click();
  const textarea = page.getByRole("textbox", { name: /어떤 점이 잘못됐나요/ });
  check(await textarea.evaluate((el) => el === document.activeElement), "the wrong form did not take focus");
  await page.getByRole("button", { name: "아니라고 저장" }).click();
  check((await page.locator("form [role=alert]").count()) === 1, "an empty note is not refused inline");
  check((await textarea.getAttribute("aria-invalid")) === "true", "the empty note field is not marked invalid");

  await textarea.fill("REFUSE");
  await page.getByRole("button", { name: "아니라고 저장" }).click();
  await page.getByText("서버가 이 판정을 받아들이지 않았습니다").waitFor({ timeout: 5000 }).catch(() => {});
  check((await page.locator("form [role=alert]").innerText()).includes("서버가 이 판정을 받아들이지 않았습니다"), "a server refusal is not shown in the form");
  check(reviewOverrides.length === 1, "a refused decision was stored");

  await textarea.fill("코드에서 쓰지 않아요.");
  await page.getByRole("button", { name: "아니라고 저장" }).click();
  await page.getByText("'아니에요' 표시를 저장했어요").waitFor({ timeout: 5000 }).catch(() => {});
  check(reviewOverrides.length === 2, "the wrong note was not saved");
  await page.reload();
  check((await page.locator("#review-progress").innerText()).includes("2개 확인"), "decisions did not survive a reload");
  check(!(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), "page scrolls horizontally at 390px");
  check((await page.evaluate(() => JSON.stringify([Object.entries(localStorage), Object.entries(sessionStorage)]))) === "[[],[]]", "browser storage is not empty");
  await context.close();
  return failed;
}

/** Code transfer consent: nothing is pre-checked, both boxes are needed, one click withdraws. */
async function settingsFlow(browser) {
  let failed = 0;
  const check = (ok, message) => {
    if (!ok) {
      failed += 1;
      write(`FAIL settings flow: ${message}`);
    }
  };
  const context = await browser.newContext({ viewport: { width: 390, height: 800 } });
  await context.addCookies([{ name: "unfolding_session", value: "good-token", url: WEB }]);
  const page = await context.newPage();
  await page.goto(WEB);
  await page.getByRole("link", { name: "설정" }).click();
  const boxes = page.getByRole("checkbox");
  await boxes.first().waitFor({ timeout: 5000 }).catch(() => {});
  check((await boxes.count()) === 2, "the two boxes are missing");
  check((await page.getByRole("checkbox", { checked: true }).count()) === 0, "a box is checked by default");

  const save = page.getByRole("button", { name: "동의 저장" });
  await boxes.first().check();
  await save.click();
  check(!codeConsents["good-token"].granted, "one box was enough to consent");
  await boxes.nth(1).check();
  await save.click();
  const withdraw = page.getByRole("button", { name: "동의 철회" });
  await withdraw.waitFor({ timeout: 5000 }).catch(() => {});
  check(codeConsents["good-token"].granted, "the consent was not saved");
  check((await page.locator("main [role=status]").allInnerTexts()).join(" ").includes("동의를 저장했습니다"), "the saved consent is not announced");

  await withdraw.click();
  await save.waitFor({ timeout: 5000 }).catch(() => {});
  check(!codeConsents["good-token"].granted, "one click did not withdraw");
  check((await page.locator("main").innerText()).includes("다시 동의하면"), "consenting again does not warn about project consents");
  check((await page.getByRole("checkbox", { checked: true }).count()) === 0, "a box stays checked after withdrawing");

  await page.goto(`${WEB}/settings?result=granted`);
  check(!(await page.locator("main").innerText()).includes("동의를 저장했습니다"), "a success line shows without a consent");
  check(!(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), "page scrolls horizontally at 390px");

  await context.addCookies([{ name: "unfolding_session", value: "off-token", url: WEB }]);
  await page.goto(`${WEB}/settings`);
  check((await page.locator("main").innerText()).includes("안내가 바뀌었습니다"), "a changed notice is not mentioned");
  await withdraw.click();
  await page.getByText("준비 중").waitFor({ timeout: 5000 }).catch(() => {});
  check(!codeConsents["off-token"].granted, "a closed switch blocked the withdrawal");
  check((await boxes.count()) === 0, "a closed switch still offers a consent");

  await context.addCookies([{ name: "unfolding_session", value: "long-token", url: WEB }]);
  await page.goto(`${WEB}/settings?result=withdrawn`);
  check(!(await page.locator("main").innerText()).includes("철회했습니다"), "an unread withdrawal is announced as done");
  await withdraw.click();
  await page.getByText("거부해 철회하지 못했습니다").waitFor({ timeout: 5000 }).catch(() => {});
  check(unreadWithdrawals.includes("user"), "a failed read blocked the withdrawal");
  check((await page.locator("main").innerText()).includes("거부해 철회하지 못했습니다"), "a refused withdrawal is not reported");
  await context.close();
  return failed;
}

/** Creating a project: without any consent, with only a part of it, and with all three boxes. */
async function creationConsentFlow(browser) {
  let failed = 0;
  const check = (ok, message) => {
    if (!ok) {
      failed += 1;
      write(`FAIL creation consent flow: ${message}`);
    }
  };
  createdProjects.length = 0;
  const consent = codeConsents["good-token"];
  Object.assign(consent, { granted: false, notice_version: null });
  const context = await browser.newContext({ viewport: { width: 390, height: 800 } });
  await context.addCookies([{ name: "unfolding_session", value: "good-token", url: WEB }]);
  const page = await context.newPage();
  const boxes = page.getByRole("checkbox");
  const submit = async (checked, landed) => {
    await page.goto(`${WEB}${SELECT_PATH}`);
    await boxes.nth(2).waitFor({ timeout: 5000 }).catch(() => {});
    check((await boxes.count()) === 3, "the three boxes are missing");
    check((await page.getByRole("checkbox", { checked: true }).count()) === 0, "a box is checked by default");
    await page.getByRole("radio").first().check();
    for (const index of checked) {
      await boxes.nth(index).check();
    }
    await page.getByRole("button", { name: "이 저장소로 프로젝트 만들기" }).click();
    await page.waitForURL(landed, { timeout: 5000 }).catch(() => {});
  };

  await submit([], /\/created\?/);
  check(createdProjects.length === 1 && !("code_transfer_consent" in createdProjects[0]), "no project without a consent");
  check(!consent.granted, "a consent was saved without a check");

  await submit([2], /error=consent-incomplete/);
  await submit([0, 2], /error=consent-incomplete/);
  check(createdProjects.length === 1 && !consent.granted, "a partial consent saved something");
  check((await page.locator("main [role=alert]").count()) === 1, "a partial consent is not announced");

  // Consented in another tab after this page was shown: the project's box alone is enough.
  await page.goto(`${WEB}${SELECT_PATH}`);
  await boxes.nth(2).waitFor({ timeout: 5000 }).catch(() => {});
  consent.granted = true;
  await page.getByRole("radio").first().check();
  await boxes.nth(2).check();
  await page.getByRole("button", { name: "이 저장소로 프로젝트 만들기" }).click();
  await page.waitForURL(/\/created\?/, { timeout: 5000 }).catch(() => {});
  check(createdProjects.length === 2, "a consent saved in another tab was ignored");
  consent.granted = false;

  await page.goto(`${WEB}${SELECT_PATH}?error=forbidden&consent=saved`);
  await boxes.nth(2).waitFor({ timeout: 5000 }).catch(() => {});
  check(!(await page.locator("main").innerText()).includes("그대로 남아 있습니다"), "a saved line shows without a consent");

  await submit([0, 1, 2], /\/created\?/);
  check(consent.granted, "the user's consent was not saved");
  check(createdProjects.length === 3 && createdProjects[2].code_transfer_consent?.notice_version === consent.notice_version, "the project's consent was not sent");

  await page.goto(`${WEB}${SELECT_PATH}`);
  await page.getByText("이미 동의한 상태입니다").waitFor({ timeout: 5000 }).catch(() => {});
  check((await boxes.count()) === 1, "a consented user is asked again");
  check(!(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), "page scrolls horizontally at 390px");
  await context.close();
  return failed;
}

/** One project's consent: from the project's navigation, given and withdrawn, also while suspended. */
async function projectConsentFlow(browser) {
  let failed = 0;
  const check = (ok, message) => {
    if (!ok) {
      failed += 1;
      write(`FAIL project consent flow: ${message}`);
    }
  };
  Object.assign(codeConsents["good-token"], { granted: true, notice_version: 4 });
  projectConsents["good-token"] = null;
  const context = await browser.newContext({ viewport: { width: 390, height: 800 } });
  await context.addCookies([{ name: "unfolding_session", value: "good-token", url: WEB }]);
  const page = await context.newPage();
  const main = page.locator("main");
  const withdraw = page.getByRole("button", { name: "이 프로젝트의 동의 철회" });

  await page.goto(`${WEB}/projects/${REVIEW_PROJECT}`);
  await page.getByRole("link", { name: "코드 전송 동의" }).click();
  const box = page.getByRole("checkbox");
  await box.waitFor({ timeout: 5000 }).catch(() => {});
  check((await box.count()) === 1 && !(await box.isChecked()), "the box is missing or checked by default");
  await box.check();
  await page.getByRole("button", { name: "동의 저장" }).click();
  await withdraw.waitFor({ timeout: 5000 }).catch(() => {});
  check(projectConsents["good-token"] !== null, "the consent was not saved");
  check((await main.innerText()).includes("동의를 저장했습니다"), "the saved consent is not announced");
  await withdraw.click();
  await box.waitFor({ timeout: 5000 }).catch(() => {});
  check(projectConsents["good-token"] === null, "one click did not withdraw");
  check(codeConsents["good-token"].granted, "the project's withdrawal touched the user's consent");
  check(!(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)), "page scrolls horizontally at 390px");

  await context.addCookies([{ name: "unfolding_session", value: "off-token", url: WEB }]);
  await page.goto(`${WEB}/projects/${REVIEW_PROJECT}`);
  await page.getByRole("link", { name: "코드 전송 동의" }).click();
  await withdraw.click({ timeout: 5000 }).catch(() => {});
  await page.getByText("동의를 철회했습니다").waitFor({ timeout: 5000 }).catch(() => {});
  check(projectConsents["off-token"] === null, "a suspended project blocked the withdrawal");

  await context.addCookies([{ name: "unfolding_session", value: "long-token", url: WEB }]);
  await page.goto(`${WEB}${CONSENT_PATH}`);
  await withdraw.click({ timeout: 5000 }).catch(() => {});
  await page.getByText("요청이 처리됐는지 확인하지 못했습니다").waitFor({ timeout: 5000 }).catch(() => {});
  check(unreadWithdrawals.includes("project"), "a failed read blocked the withdrawal");
  check((await main.innerText()).includes("요청이 처리됐는지 확인하지 못했습니다"), "an unknown outcome is not reported");
  await context.close();
  return failed;
}

const api = await startFakeApi();
const web = await startWeb();
const browser = await chromium.launch(
  process.env.CHROME_PATH === undefined
    ? { channel: "chrome" }
    : { executablePath: process.env.CHROME_PATH },
);

let failures = 0;
let runs = 0;
try {
  for (const mode of MODES) {
    for (const viewport of VIEWPORTS) {
      const context = await browser.newContext({ colorScheme: mode, viewport });
      for (const scene of SCENES) {
        await context.clearCookies();
        if (scene.cookie !== undefined) {
          await context.addCookies([{ name: "unfolding_session", value: scene.cookie, url: WEB }]);
        }
        const page = await context.newPage();
        await page.goto(`${WEB}${scene.path}`);
        await page.evaluate(() => document.fonts.ready);
        const { violations } = await new AxeBuilder({ page }).withTags(TAGS).analyze();
        runs += 1;
        for (const violation of violations) {
          failures += 1;
          const where = `${scene.name} ${mode} ${viewport.width}px`;
          write(`FAIL ${where}: ${violation.id} (${violation.impact ?? "n/a"}) ${violation.help}`);
          for (const node of violation.nodes) {
            write(`  ${node.target.join(" ")}: ${node.failureSummary?.split("\n")[1]?.trim() ?? ""}`);
          }
        }
        const focus = await tabThrough(page);
        if (focus.stops === 0) {
          failures += 1;
          write(`FAIL ${scene.name} ${mode} ${viewport.width}px: keyboard reaches no focusable element`);
        }
        for (const missing of focus.withoutOutline) {
          failures += 1;
          write(`FAIL ${scene.name} ${mode} ${viewport.width}px: no focus outline on ${missing}`);
        }
        await page.close();
      }
      await context.close();
    }
  }
  failures += await connectionFlow(browser);
  failures += await reviewFlow(browser);
  failures += await settingsFlow(browser);
  failures += await creationConsentFlow(browser);
  failures += await projectConsentFlow(browser);
} finally {
  await browser.close();
  web.kill();
  api.close();
}

write(`axe: ${runs} page checks, ${failures} violation(s)`);
process.exit(failures === 0 ? 0 : 1);
