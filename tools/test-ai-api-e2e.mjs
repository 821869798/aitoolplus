#!/usr/bin/env node
/**
 * Comprehensive non-headless real-window lockstep E2E test for AI ToolPlus
 * Local AI HTTP API (no MCP) + MioWire-parity Master-Detail Call History.
 *
 * Uses `nsh test scratch/ai_api_live_ui.test.tsx --target windows` (NO `--headless`)
 * with milestone screenshots (`scratch/e2e-sync/*.png`) so Node.js can make real
 * HTTP/TCP requests, run a local mock provider server, seed isolated fixtures, and
 * verify live UI & disk updates across EVERY non-backup domain — plus Phase 2
 * restart auto-start persistence when `ai_api_enabled: true`.
 */

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";

const API_PORT = 47348;
const REPO_ROOT = process.cwd();
const SCRATCH_DIR = path.join(REPO_ROOT, "scratch");
const SYNC_DIR = path.join(SCRATCH_DIR, "e2e-sync");
const TSX_FILE = path.join(SCRATCH_DIR, "ai_api_live_ui.test.tsx");
const TSX_BOOT_FILE = path.join(SCRATCH_DIR, "ai_api_autostart.test.tsx");
const SECRET_TOKEN = "sk-e2e-super-secret-999";
const MCP_SECRET = "mcp-secret-123";

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function logStep(title) {
  console.log(`\n==> ${title}`);
}

function rawHttpCall(port, method, reqPath, body = "", headers = {}) {
  return new Promise((resolve, reject) => {
    const socket = net.createConnection({ host: "127.0.0.1", port });
    socket.setTimeout(15_000);
    const bodyBuf = Buffer.from(body, "utf8");
    const hdrs = {
      Host: `127.0.0.1:${port}`,
      "Content-Type": "application/json",
      "Content-Length": String(bodyBuf.length),
      Connection: "close",
      ...headers,
    };
    let head = `${method} ${reqPath} HTTP/1.1\r\n`;
    for (const [k, v] of Object.entries(hdrs)) {
      head += `${k}: ${v}\r\n`;
    }
    head += "\r\n";

    const chunks = [];
    socket.on("connect", () => {
      socket.write(head);
      if (bodyBuf.length > 0) socket.write(bodyBuf);
    });
    socket.on("data", (chunk) => chunks.push(chunk));
    socket.on("timeout", () => {
      socket.destroy(new Error(`HTTP request timed out: ${method} ${reqPath}`));
    });
    socket.on("error", reject);
    socket.on("end", () => {
      const raw = Buffer.concat(chunks).toString("utf8");
      const sep = raw.indexOf("\r\n\r\n");
      if (sep < 0) {
        reject(new Error(`Malformed HTTP response: ${raw}`));
        return;
      }
      const headerPart = raw.slice(0, sep);
      const rawBody = raw.slice(sep + 4);
      const firstLine = headerPart.split("\r\n")[0] ?? "";
      const status = Number(firstLine.split(" ")[1] ?? "0");
      let parsed;
      try {
        parsed = JSON.parse(rawBody);
      } catch {
        parsed = { ok: false, error: { code: "invalid_json", message: rawBody } };
      }
      resolve({ status, body: parsed, rawBody });
    });
  });
}

async function waitForFile(filePath, child, getLog, timeoutMs = 120_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (fs.existsSync(filePath) && fs.statSync(filePath).size > 0) {
      return;
    }
    if (child.exitCode !== null) {
      throw new Error(
        `nsh test exited early (code ${child.exitCode}) while waiting for ${path.basename(filePath)}\n${getLog()}`,
      );
    }
    await sleep(100);
  }
  throw new Error(`Timed out waiting for milestone ${path.basename(filePath)}\n${getLog()}`);
}

async function waitForFileContent(filePath, predicate, timeoutMs = 5_000, desc = filePath) {
  const deadline = Date.now() + timeoutMs;
  let last = null;
  while (Date.now() < deadline) {
    last = fs.existsSync(filePath) ? fs.readFileSync(filePath, "utf8") : null;
    if (predicate(last)) return last;
    await sleep(100);
  }
  throw new Error(`Timed out waiting for ${desc} (last=${JSON.stringify(last)})`);
}

function killTree(pid) {
  if (!pid) return;
  try {
    if (process.platform === "win32") {
      spawnSync("taskkill", ["/T", "/F", "/PID", String(pid)], {
        stdio: "ignore",
        windowsHide: true,
      });
    } else {
      process.kill(-pid, "SIGTERM");
    }
  } catch {
    // ignore cleanup errors
  }
}

function startMockProviderServer() {
  return new Promise((resolve, reject) => {
    const server = http.createServer((req, res) => {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ data: [{ id: "mock-model-1" }] }));
    });
    server.on("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const addr = server.address();
      resolve({ server, port: addr.port, baseUrl: `http://127.0.0.1:${addr.port}` });
    });
  });
}

function seedFixtures(homeDir, appDataDir) {
  // 1. Seed minimal Claude Code settings.json so takeover / runtime tests have a real file
  const claudeDir = path.join(homeDir, ".claude");
  fs.mkdirSync(claudeDir, { recursive: true });
  fs.writeFileSync(
    path.join(claudeDir, "settings.json"),
    JSON.stringify({ env: {} }, null, 2),
    "utf8",
  );

  // 2. Seed local Claude Code Skill for sync_skills / toggle_skill_tool / delete_skill
  const seededSkillDir = path.join(claudeDir, "skills", "e2e-seeded-skill");
  fs.mkdirSync(seededSkillDir, { recursive: true });
  fs.writeFileSync(
    path.join(seededSkillDir, "SKILL.md"),
    "---\nname: e2e-seeded-skill\ndescription: Seeded E2E skill for live UI test\n---\n\n# Seeded E2E Skill\n",
    "utf8",
  );

  // 3. Seed 2 dummy Antigravity accounts
  const nowSec = Math.floor(Date.now() / 1000);
  const agStore = {
    accounts: [
      {
        id: "ag-e2e-alpha",
        email: "e2e-alpha@example.com",
        access_token: "tok-alpha-dummy",
        refresh_token: "ref-alpha-dummy",
        expiry_timestamp: nowSec + 3600,
        tier: "PRO",
        is_active: true,
        created_at: nowSec - 1000,
        last_used: nowSec - 100,
        disabled: false,
      },
      {
        id: "ag-e2e-beta",
        email: "e2e-beta@example.com",
        access_token: "tok-beta-dummy",
        refresh_token: "ref-beta-dummy",
        expiry_timestamp: nowSec + 3600,
        tier: "FREE",
        is_active: false,
        created_at: nowSec - 2000,
        last_used: nowSec - 200,
        disabled: false,
      },
    ],
    active_account_id: "ag-e2e-alpha",
  };
  fs.writeFileSync(
    path.join(appDataDir, "antigravity_accounts.json"),
    JSON.stringify(agStore, null, 2),
    "utf8",
  );

  // 4. Seed 1 dummy Claude Code session JSONL
  const projDir = path.join(claudeDir, "projects", "e2e-proj");
  fs.mkdirSync(projDir, { recursive: true });
  const nowIso = new Date().toISOString();
  const sessionLines = [
    JSON.stringify({ type: "session", id: "e2e-sess-001", cwd: "D:\\e2e-proj", timestamp: nowIso }),
    JSON.stringify({ type: "user", message: { role: "user", content: "Hello E2E session keyword-xyz" }, timestamp: nowIso }),
    JSON.stringify({ type: "assistant", message: { role: "assistant", content: [{ type: "text", text: "E2E reply ok" }] }, timestamp: nowIso }),
  ];
  const sessionPath = path.join(projDir, "e2e-sess-001.jsonl");
  fs.writeFileSync(sessionPath, sessionLines.join("\n") + "\n", "utf8");

  return { sessionPath };
}

function buildPhase1Tsx() {
  const syncRel = "scratch/e2e-sync";
  return `import { expect, open, test } from "nsh/test";

test("AI HTTP API full real-window E2E + Master-Detail History", async () => {
  const app = await open("..", { width: 1180, height: 760 });
  await app.waitFor("id:sidebar", { timeout: 25_000 });

  // Stage 1: Default OFF -> Toggle ON
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-tab-4", { timeout: 25_000 });
  await app.press("id:settings-tab-4");
  await app.waitFor("id:ai-api-toggle", { timeout: 25_000 });
  await app.waitFor("text:/^未启动 ·/", { timeout: 25_000 });
  await app.press("id:ai-api-toggle");
  await app.waitFor("text:/^运行中 · http:\\\\/\\\\/127\\\\.0\\\\.0\\\\.1:${API_PORT}/", { timeout: 25_000 });
  await app.screenshot("${syncRel}/01-api-on.png");

  // Stage 3: Live UI navigation + provider created (dryRun did NOT mutate UI)
  await app.waitFor("id:prov-add", { timeout: 25_000 });
  await app.waitFor("text:API-E2E-Claude", { timeout: 25_000 });
  expect(app.shows("text:API-E2E-DryRun")).toBe(false);
  await app.screenshot("${syncRel}/02-provider-created.png");

  // Stage 5: Provider applied + renamed live
  await app.waitFor("text:当前使用", { timeout: 25_000 });
  await app.waitFor("text:API-E2E-Claude-Renamed", { timeout: 25_000 });
  await app.screenshot("${syncRel}/03-provider-applied.png");

  // Stage 7: Prompt created + activated live
  await app.waitFor("id:prompt-add", { timeout: 25_000 });
  await app.waitFor("text:API-E2E-Prompt", { timeout: 25_000 });
  await app.waitFor("text:已启用", { timeout: 25_000 });
  await app.screenshot("${syncRel}/04-prompt-active.png");

  // Stage 9: MCP server created live
  await app.waitFor("id:mcp-add", { timeout: 25_000 });
  await app.waitFor("text:api-e2e-mcp", { timeout: 25_000 });
  await app.screenshot("${syncRel}/05-mcp-created.png");

  // Stage 11: OpenCode plugin added live
  await app.waitFor("id:opencode-plugins-card", { timeout: 25_000 });
  await app.waitFor("text:e2e-demo-plugin", { timeout: 25_000 });
  await app.screenshot("${syncRel}/06-plugin-added.png");

  // Stage 13: OpenCode plugin removed live + Sidebar visible_tools hid Codex live
  await app.waitFor("text:e2e-demo-plugin", { state: "gone", timeout: 25_000 });
  await app.waitFor("id:nav-codex", { state: "gone", timeout: 25_000 });
  await app.screenshot("${syncRel}/07-codex-hidden.png");

  // Stage 15: Sidebar Codex restored live + Language live switch to EN
  await app.waitFor("id:nav-codex", { timeout: 25_000 });
  await app.waitFor("text:General", { timeout: 25_000 });
  await app.screenshot("${syncRel}/08-lang-en.png");

  // Stage 17: Gateway turned ON live
  await app.waitFor("id:gw-toggle", { timeout: 25_000 });
  await app.waitFor("text:网关运行中", { timeout: 25_000 });
  await app.screenshot("${syncRel}/09-gateway-on.png");

  // Stage 19: Skills page shows seeded skill live
  await app.waitFor("text:e2e-seeded-skill", { timeout: 25_000 });
  await app.screenshot("${syncRel}/10-skill-synced.png");

  // Stage 21: Skill deleted live + Antigravity seeded accounts & VIP-E2E label visible live
  await app.waitFor("text:e2e-seeded-skill", { state: "gone", timeout: 25_000 });
  await app.waitFor("id:ag-card-ag-e2e-alpha", { timeout: 25_000 });
  await app.waitFor("text:VIP-E2E", { timeout: 25_000 });
  await app.screenshot("${syncRel}/11-ag-updated.png");

  // Stage 23: Beta account deleted live + Sessions page loaded
  await app.waitFor("id:ag-card-ag-e2e-beta", { state: "gone", timeout: 25_000 });
  await app.waitFor("id:sessions-cleanup-btn", { timeout: 25_000 });
  await app.screenshot("${syncRel}/12-sessions-ready.png");

  // Stage 25: AI Agent tab live history count + Managed Skill install
  await app.waitFor("id:ai-api-history-btn", { timeout: 25_000 });
  await app.waitFor("text:/^调用历史 \\\\([1-9]\\\\d*\\\\)$/", { timeout: 25_000 });
  await app.waitFor("id:ai-skill-install-agents", { timeout: 25_000 });
  await app.press("id:ai-skill-install-agents");
  await app.waitFor("id:ai-skill-uninstall-agents", { timeout: 25_000 });
  await app.screenshot("${syncRel}/13-skill-installed.png");

  // Wait for Node to tamper SKILL.md and signal via About tab
  await app.waitFor("id:settings-about-icon", { timeout: 25_000 });

  // Stage 27: Skill update/uninstall/custom dir + MioWire Master-Detail History Modal + Toggle OFF
  await app.press("id:settings-tab-4");
  await app.waitFor("id:ai-api-refresh-btn", { timeout: 25_000 });
  await app.press("id:ai-api-refresh-btn");
  await app.waitFor("id:ai-skill-row-agents >> text:可更新", { timeout: 25_000 });
  await app.press("id:ai-skill-install-agents");
  await app.waitFor("id:ai-skill-row-agents >> text:已安装（最新）", { timeout: 25_000 });
  await app.press("id:ai-skill-uninstall-agents");
  await app.waitFor("id:ai-skill-install-agents", { timeout: 25_000 });

  await app.type("id:ai-skill-custom-input", "~/custom-skills");
  expect(app.value("id:ai-skill-custom-input")).toBe("~/custom-skills");
  // Wait for the preceding uninstall toast to clear so it cannot overlap the bottom-right button
  await app.waitFor("id:toast-banner", { state: "gone", timeout: 6_000 });
  await app.press("id:ai-skill-custom-install");
  await app.waitFor("text:/custom-skills.*SKILL\\\\.md/", { timeout: 10_000 });

  await app.press("id:ai-api-history-btn");
  await app.waitFor("id:ai-api-history-modal", { timeout: 25_000 });
  await app.waitFor("text:/^API 请求历史 \\\\([1-9]\\\\d*\\\\/100\\\\)$/", { timeout: 25_000 });
  await app.waitFor("id:ai-api-history-list", { timeout: 25_000 });
  await app.waitFor("id:ai-api-history-detail", { timeout: 25_000 });
  await app.waitFor("id:ai-api-history-item-0", { timeout: 25_000 });
  await app.waitFor("id:ai-api-history-item-1", { timeout: 25_000 });

  await app.press("id:ai-api-history-item-1");
  await app.press("id:ai-api-history-modal >> text:请求");
  const reqJoined = app.texts().join("\\n");
  expect(reqJoined.includes("${SECRET_TOKEN}")).toBe(false);
  expect(reqJoined.includes("${MCP_SECRET}")).toBe(false);

  await app.press("id:ai-api-history-item-0");
  await app.press("id:ai-api-history-modal >> text:响应");
  const respJoined = app.texts().join("\\n");
  expect(respJoined.includes("${SECRET_TOKEN}")).toBe(false);
  expect(respJoined.includes("${MCP_SECRET}")).toBe(false);
  expect(respJoined.includes('"totalInputTokens": "***"')).toBe(false);
  await app.screenshot("${syncRel}/14-history-master-detail.png");

  await app.press("id:ai-api-history-copy");
  await app.press("id:ai-api-history-clear");
  await app.waitFor("text:暂无调用记录", { timeout: 25_000 });
  await app.waitFor("text:选择一条请求查看详情", { timeout: 25_000 });
  await app.press("id:ai-api-history-close");
  await app.waitFor("id:ai-api-history-modal", { state: "gone", timeout: 25_000 });

  await app.press("id:ai-api-toggle");
  await app.waitFor("text:/^未启动 ·/", { timeout: 25_000 });
  await app.screenshot("${syncRel}/15-api-off.png");
}, 180_000);
`;
}

function buildPhase2Tsx() {
  const syncRel = "scratch/e2e-sync";
  return `import { open, test } from "nsh/test";

test("AI HTTP API auto-starts on launch when ai_api_enabled is true", async () => {
  const app = await open("..", { width: 1180, height: 760 });
  await app.waitFor("id:sidebar", { timeout: 25_000 });
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-tab-4", { timeout: 25_000 });
  await app.press("id:settings-tab-4");
  await app.waitFor("text:/^运行中 · http:\\\\/\\\\/127\\\\.0\\\\.0\\\\.1:${API_PORT}/", { timeout: 25_000 });
  await app.screenshot("${syncRel}/16-autostart-on.png");
  // Give Node's health check probe a moment before the test exits and stops the server
  await app.wait(1500);
});
`;
}

function spawnNshTest(relFile, env) {
  let runLog = "";
  const cmd = process.platform === "win32" ? "nsh.exe" : "nsh";
  const child = spawn(cmd, ["test", relFile, "--target", "windows", "-v"], {
    cwd: REPO_ROOT,
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  child.stdout.on("data", (d) => {
    const s = d.toString("utf8");
    runLog += s;
    process.stdout.write(`[nsh test] ${s}`);
  });
  child.stderr.on("data", (d) => {
    const s = d.toString("utf8");
    runLog += s;
    process.stderr.write(`[nsh test] ${s}`);
  });
  return { child, getLog: () => runLog, exitPromise: new Promise((resolve) => child.on("close", resolve)) };
}

async function main() {
  const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), "aitoolplus-nsh-e2e-"));
  const homeDir = path.join(tmpRoot, "home");
  const appDataDir = path.join(tmpRoot, "appdata");
  fs.mkdirSync(homeDir, { recursive: true });
  fs.mkdirSync(appDataDir, { recursive: true });
  const settingsFile = path.join(appDataDir, "settings.json");
  fs.writeFileSync(
    settingsFile,
    JSON.stringify({ language: "zh", usage_models_dev_auto_sync: false, ai_api_enabled: false }, null, 2),
    "utf8",
  );

  const { sessionPath } = seedFixtures(homeDir, appDataDir);
  const mockSrv = await startMockProviderServer();
  console.log(`Isolated temp env: ${tmpRoot}`);
  console.log(`Mock provider server: ${mockSrv.baseUrl}`);

  fs.rmSync(SYNC_DIR, { recursive: true, force: true });
  fs.mkdirSync(SYNC_DIR, { recursive: true });
  fs.writeFileSync(TSX_FILE, buildPhase1Tsx(), "utf8");
  fs.writeFileSync(TSX_BOOT_FILE, buildPhase2Tsx(), "utf8");

  const env = {
    ...process.env,
    RUSTUP_TOOLCHAIN: "stable",
    CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER: "lld-link",
    AITOOLPLUS_HOME: homeDir,
    AITOOLPLUS_APPDATA: appDataDir,
    AITOOLPLUS_AI_API_PORT: String(API_PORT),
  };

  let activeChild = null;
  const milestone = (name) => path.join(SYNC_DIR, name);

  try {
    // =========================================================================
    // PHASE 1: Full E2E across all non-backup domains + Master-Detail History
    // =========================================================================
    const p1 = spawnNshTest("scratch/ai_api_live_ui.test.tsx", env);
    activeChild = p1.child;

    // 1-2: Default OFF -> Toggle ON -> Discovery + Security + Provider create + test_provider
    logStep("1-2. Wait API ON -> Discovery + Security guards + Provider create + mock test_provider");
    await waitForFile(milestone("01-api-on.png"), p1.child, p1.getLog, 300_000);

    assert.equal((await rawHttpCall(API_PORT, "GET", "/api/ai")).status, 200);
    const healthRes = await rawHttpCall(API_PORT, "GET", "/api/ai/health");
    assert.equal(healthRes.status, 200);
    const instanceId = healthRes.body.data.instance_id;
    assert.ok(typeof instanceId === "string" && instanceId.length > 4);

    const invoke = (capability, args = {}, mode, overrideInst) => {
      const q = mode ? `?mode=${mode}` : "";
      return rawHttpCall(
        API_PORT,
        "POST",
        `/api/ai/invoke${q}`,
        JSON.stringify({ instance_id: overrideInst ?? instanceId, capability, arguments: args }),
      );
    };

    const capsRes = await rawHttpCall(API_PORT, "GET", "/api/ai/capabilities");
    assert.equal(capsRes.status, 200);
    assert.ok(capsRes.body.data.capabilities.length >= 56, `Expected >=56 caps, got ${capsRes.body.data.capabilities.length}`);
    assert.equal((await rawHttpCall(API_PORT, "GET", "/api/ai/capabilities/check_app_updates")).status, 200);
    const recZh = await rawHttpCall(API_PORT, "GET", `/api/ai/capabilities/recommend?intent=${encodeURIComponent("切换供应商")}`);
    assert.ok(recZh.body.data.capabilities.some((c) => c.name === "apply_provider"));
    const recEn = await rawHttpCall(API_PORT, "GET", "/api/ai/capabilities/recommend?intent=gateway");
    assert.ok(recEn.body.data.capabilities.some((c) => c.name === "get_gateway_status"));
    assert.equal((await rawHttpCall(API_PORT, "GET", "/api/ai/capabilities/delete_provider")).body.data.dangerous, true);

    assert.equal((await rawHttpCall(API_PORT, "GET", "/api/ai/health", "", { Host: `evil.example:${API_PORT}` })).status, 403);
    assert.equal((await rawHttpCall(API_PORT, "GET", "/api/ai/health", "", { Origin: "https://evil.example" })).status, 403);
    assert.equal((await invoke("get_status", {}, undefined, "deadbeef00000000")).status, 409);
    assert.equal((await invoke("definitely_missing_capability")).status, 404);
    assert.equal((await rawHttpCall(API_PORT, "POST", "/api/ai/invoke", "{not-json")).status, 400);

    assert.equal((await invoke("navigate_ui", { page: "claude_code", tool_tab: "providers" })).status, 200);
    assert.equal(
      (await invoke("create_provider", { tool: "claude_code", name: "API-E2E-DryRun", settings: { env: { ANTHROPIC_AUTH_TOKEN: SECRET_TOKEN } } }, "dryRun")).body.data.dry_run,
      true,
    );
    const provCreate = await invoke("create_provider", {
      tool: "claude_code",
      name: "API-E2E-Claude",
      category: "custom",
      settings: {
        env: {
          ANTHROPIC_BASE_URL: mockSrv.baseUrl,
          ANTHROPIC_AUTH_TOKEN: SECRET_TOKEN,
        },
      },
    });
    assert.equal(provCreate.status, 200);
    assert.equal(provCreate.rawBody.includes(SECRET_TOKEN), false, "create_provider leaked secret!");
    assert.equal(provCreate.body.data.provider.settings.env.ANTHROPIC_AUTH_TOKEN, "***");
    const provId = provCreate.body.data.provider.id;
    assert.equal((await invoke("list_providers", { tool: "claude_code" })).rawBody.includes(SECRET_TOKEN), false);

    // Real connectivity test against local mock HTTP server
    const testRes = await invoke("test_provider", { tool: "claude_code", provider_id: provId });
    assert.equal(testRes.status, 200, `test_provider failed: ${testRes.rawBody}`);
    assert.equal(testRes.body.data.ok, true, `test_provider expected ok=true, got: ${testRes.rawBody}`);
    console.log(`test_provider mock OK (${testRes.body.data.latency_ms} ms)`);

    // 3-4: Apply + Rename + Common Config + Runtime Files whitelist/traversal guard
    logStep("3-4. Wait provider card -> Apply/Rename + Common Config + Runtime Files");
    await waitForFile(milestone("02-provider-created.png"), p1.child, p1.getLog, 30_000);
    assert.equal((await rawHttpCall(API_PORT, "GET", "/api/ai/scope")).body.data.page, "claude_code");
    assert.equal((await invoke("apply_provider", { tool: "claude_code", provider_id: provId })).status, 200);
    assert.equal((await invoke("update_provider", { tool: "claude_code", provider_id: provId, new_name: "API-E2E-Claude-Renamed" })).status, 200);

    assert.equal((await invoke("save_tool_common_config", { tool: "claude_code", common_config: '{"e2eCommon":true}' })).status, 200);
    const commonGet = await invoke("get_tool_common_config", { tool: "claude_code" });
    assert.equal(commonGet.body.data.common_config.e2eCommon, true);

    const rtList = await invoke("list_runtime_files", { tool: "claude_code" });
    assert.equal(rtList.status, 200);
    assert.ok(rtList.body.data.files.length >= 1);
    const rtLabel = rtList.body.data.files[0].label;
    assert.equal((await invoke("read_runtime_file", { tool: "claude_code", path: "../../etc/passwd" })).status, 404, "path traversal must be blocked!");
    assert.equal((await invoke("write_runtime_file", { tool: "claude_code", label: rtLabel, content: "{}" }, "dryRun")).body.data.dangerous, true);
    assert.equal((await invoke("read_runtime_file", { tool: "claude_code", label: rtLabel })).status, 200);

    // 5-6: Delete provider + Prompts CRUD + live CLAUDE.md
    logStep("5-6. Wait provider applied/renamed -> Delete + Prompts CRUD & live CLAUDE.md");
    await waitForFile(milestone("03-provider-applied.png"), p1.child, p1.getLog, 30_000);
    assert.equal((await invoke("delete_provider", { tool: "claude_code", provider_id: provId }, "dryRun")).body.data.dangerous, true);
    assert.equal((await invoke("delete_provider", { tool: "claude_code", provider_id: provId })).status, 200);

    assert.equal((await invoke("navigate_ui", { page: "claude_code", tool_tab: "prompts" })).status, 200);
    const promptCreate = await invoke("save_prompt", { tool: "claude_code", name: "API-E2E-Prompt", content: "# Rule from API" });
    const promptId = promptCreate.body.data.prompt.id;
    const claudeMdPath = path.join(homeDir, ".claude", "CLAUDE.md");
    assert.equal((await invoke("apply_prompt", { tool: "claude_code", prompt_id: promptId })).status, 200);
    await waitForFileContent(claudeMdPath, (c) => c === "# Rule from API", 5_000, "CLAUDE.md v1");
    assert.equal((await invoke("save_prompt", { tool: "claude_code", prompt_id: promptId, name: "API-E2E-Prompt", content: "# Rule v2" })).status, 200);
    await waitForFileContent(claudeMdPath, (c) => c === "# Rule v2", 5_000, "CLAUDE.md v2");

    // 7-8: Unapply/Delete prompt + MCP CRUD/redaction
    logStep("7-8. Wait prompt active -> Unapply/Delete + MCP create");
    await waitForFile(milestone("04-prompt-active.png"), p1.child, p1.getLog, 30_000);
    assert.equal((await invoke("apply_prompt", { tool: "claude_code", unapply: true })).status, 200);
    await waitForFileContent(claudeMdPath, (c) => c === null, 5_000, "CLAUDE.md removed");
    assert.equal((await invoke("delete_prompt", { tool: "claude_code", prompt_id: promptId })).status, 200);

    assert.equal((await invoke("navigate_ui", { page: "mcp" })).status, 200);
    const mcpCreate = await invoke("save_mcp_server", {
      name: "api-e2e-mcp",
      server_type: "stdio",
      config: { command: "echo", args: ["hi"], env: { API_KEY: MCP_SECRET } },
      enabled: true,
    });
    assert.equal(mcpCreate.rawBody.includes(MCP_SECRET), false, "save_mcp_server leaked secret!");
    assert.equal(mcpCreate.body.data.server.server_config.env.API_KEY, "***");
    const mcpId = mcpCreate.body.data.server.id;

    // 9-10: MCP toggle/delete + OpenCode Plugins add live
    logStep("9-10. Wait MCP created -> Toggle/Delete + OpenCode plugin add live");
    await waitForFile(milestone("05-mcp-created.png"), p1.child, p1.getLog, 30_000);
    assert.equal((await invoke("toggle_mcp_server", { server_id: mcpId, enabled: false })).status, 200);
    assert.equal((await invoke("list_mcp_servers")).body.data.servers.find((s) => s.id === mcpId)?.management_enabled, false);
    assert.equal((await invoke("delete_mcp_server", { server_id: mcpId })).status, 200);

    assert.equal((await invoke("list_plugins", { tool: "opencode" })).status, 200);
    assert.equal((await invoke("navigate_ui", { page: "opencode", tool_tab: "addons" })).status, 200);
    assert.equal((await invoke("toggle_plugin", { tool: "opencode", plugin_id: "e2e-demo-plugin", enabled: true })).status, 200);

    // 11-12: Remove plugin live + hide Codex via visible_tools + set currency CNY
    logStep("11-12. Wait OpenCode plugin live -> Remove + hide Codex in sidebar + set CNY");
    await waitForFile(milestone("06-plugin-added.png"), p1.child, p1.getLog, 30_000);
    assert.equal((await invoke("toggle_plugin", { tool: "opencode", plugin_id: "e2e-demo-plugin", enabled: false })).status, 200);
    const hideCodex = await invoke("update_settings", {
      visible_tools: ["claude_code", "opencode", "pi"],
      usage_currency: "CNY",
    });
    assert.equal(hideCodex.status, 200);
    assert.equal(hideCodex.body.data.usage_currency, "CNY");

    // 13-14: Restore Codex + switch language EN
    logStep("13-14. Wait Codex hidden -> Restore Codex + Language EN");
    await waitForFile(milestone("07-codex-hidden.png"), p1.child, p1.getLog, 30_000);
    assert.equal((await invoke("update_settings", { visible_tools: ["claude_code", "codex", "opencode", "pi"] })).status, 200);
    assert.equal((await invoke("navigate_ui", { page: "settings", settings_tab: "general" })).status, 200);
    assert.equal((await invoke("update_settings", { language: "en" })).status, 200);

    // 15-16: Restore ZH + Gateway ON + advanced config
    logStep("15-16. Wait EN language -> Restore ZH + Gateway ON + retryable status codes");
    await waitForFile(milestone("08-lang-en.png"), p1.child, p1.getLog, 30_000);
    assert.equal((await invoke("update_settings", { language: "zh" })).status, 200);
    assert.equal((await invoke("navigate_ui", { page: "gateway" })).status, 200);
    const gwOn = await invoke("set_gateway_state", {
      running: true,
      port: 15889,
      failover_enabled: true,
      retryable_status_codes: "429,500-504",
    });
    assert.equal(gwOn.status, 200);
    assert.equal(gwOn.body.data.running, true);

    // 17-18: Test CLI takeover ON/OFF + stop gateway + Usage pricing CRUD + Skills sync
    logStep("17-18. Wait Gateway ON -> CLI takeover ON/OFF + Stop + Pricing CRUD + sync_skills");
    await waitForFile(milestone("09-gateway-on.png"), p1.child, p1.getLog, 30_000);
    const takeOn = await invoke("set_cli_takeover", { cli: "claude", enabled: true });
    assert.equal(takeOn.status, 200);
    const takeOff = await invoke("set_cli_takeover", { cli: "claude", enabled: false });
    assert.equal(takeOff.status, 200);
    assert.equal((await invoke("set_gateway_state", { running: false })).status, 200);

    // Usage pricing roundtrip
    assert.equal(
      (await invoke("save_model_pricing", { model_id: "e2e-model-x", input_cost_per_million: 1.5, output_cost_per_million: 6.0 })).status,
      200,
    );
    assert.ok((await invoke("list_model_pricing")).body.data.pricing.some((p) => p.modelId === "e2e-model-x" || p.model_id === "e2e-model-x"));
    assert.equal((await invoke("delete_model_pricing", { model_id: "e2e-model-x" })).status, 200);

    // Remaining read endpoints
    for (const [cap, args] of [
      ["get_status", {}],
      ["get_settings", {}],
      ["list_local_env", {}],
      ["list_gateway_requests", { limit: 10 }],
      ["get_usage_summary", { range: "today" }],
      ["get_usage_breakdown", { group_by: "model", range: "7d" }],
      ["list_usage_logs", { range: "today", page: 0, page_size: 10 }],
    ]) {
      const r = await invoke(cap, args);
      assert.equal(r.status, 200, `${cap} failed: ${r.rawBody}`);
    }

    const syncRes = await invoke("sync_skills", { import_existing: true });
    assert.equal(syncRes.status, 200);
    assert.ok(syncRes.body.data.skill_count >= 1, `Expected imported seeded skill, got: ${syncRes.rawBody}`);
    assert.equal((await invoke("navigate_ui", { page: "skills" })).status, 200);

    // 19-20: Toggle & Delete seeded skill + Antigravity label/toggle live
    logStep("19-20. Wait seeded skill live -> Toggle/Delete + Antigravity label/toggle live");
    await waitForFile(milestone("10-skill-synced.png"), p1.child, p1.getLog, 30_000);
    const skillList = (await invoke("list_skills")).body.data.skills;
    const seededSkill = skillList.find((s) => s.name === "e2e-seeded-skill");
    assert.ok(seededSkill, `Expected e2e-seeded-skill in list_skills, got: ${JSON.stringify(skillList)}`);
    assert.equal((await invoke("toggle_skill_tool", { skill_id: seededSkill.id, enabled: false })).status, 200);
    assert.equal((await invoke("delete_skill", { skill_id: seededSkill.id })).status, 200);

    assert.equal((await invoke("navigate_ui", { page: "antigravity" })).status, 200);
    const agList = (await invoke("list_antigravity_accounts")).body.data.accounts;
    assert.equal(agList.length, 2);
    assert.equal((await invoke("update_antigravity_account", { account_id: "ag-e2e-alpha", custom_label: "VIP-E2E" })).status, 200);
    assert.equal((await invoke("toggle_antigravity_account", { account_id: "ag-e2e-alpha" })).status, 200);

    // 21-22: Delete beta account + navigate Sessions + list/search/messages/export
    logStep("21-22. Wait VIP-E2E live -> Delete beta account + Sessions export/search/delete");
    await waitForFile(milestone("11-ag-updated.png"), p1.child, p1.getLog, 30_000);
    assert.equal((await invoke("delete_antigravity_account", { account_id: "ag-e2e-beta" })).status, 200);

    assert.equal((await invoke("navigate_ui", { page: "claude_code", tool_tab: "sessions" })).status, 200);
    const sessList = (await invoke("list_sessions", { tool: "claude_code", limit: 20 })).body.data.sessions;
    assert.ok(sessList.some((s) => (s.sessionId ?? s.session_id) === "e2e-sess-001"), `Expected e2e-sess-001, got: ${JSON.stringify(sessList)}`);
    assert.equal((await invoke("search_sessions", { tool: "claude_code", query: "keyword-xyz", limit: 10 })).status, 200);
    assert.equal((await invoke("get_session_messages", { tool: "claude_code", session_id: "e2e-sess-001", max_messages: 20 })).status, 200);
    const exported = await invoke("export_session_markdown", { tool: "claude_code", session_id: "e2e-sess-001" });
    assert.equal(exported.status, 200);
    assert.ok(exported.body.data.markdown.includes("Hello E2E session"), "Exported markdown missing content");

    // 23-24: Delete session + go AI Agent tab
    logStep("23-24. Wait Sessions ready -> Delete session + verify disk removed + Go AI Agent tab");
    await waitForFile(milestone("12-sessions-ready.png"), p1.child, p1.getLog, 30_000);
    const delSess = await invoke("delete_sessions", { tool: "claude_code", session_ids: ["e2e-sess-001"] });
    assert.equal(delSess.status, 200);
    assert.equal(fs.existsSync(sessionPath), false, "Seeded session JSONL should be deleted");
    assert.equal((await invoke("navigate_ui", { page: "settings", settings_tab: "ai_agent" })).status, 200);

    // 25-26: Wait agents Skill installed -> tamper -> signal About tab
    logStep("25-26. Wait agents Skill installed -> Tamper -> Signal About tab");
    await waitForFile(milestone("13-skill-installed.png"), p1.child, p1.getLog, 30_000);
    const skillFile = path.join(homeDir, ".agents", "skills", "aitoolplus", "SKILL.md");
    const markerFile = path.join(homeDir, ".agents", "skills", "aitoolplus", ".aitoolplus-skill");
    assert.equal(fs.existsSync(skillFile), true);
    assert.equal(fs.existsSync(markerFile), true);
    fs.writeFileSync(skillFile, "tampered content", "utf8");
    assert.equal((await invoke("navigate_ui", { page: "settings", settings_tab: "about" })).status, 200);

    // 27-28: Wait Master-Detail History Modal + Toggle OFF
    logStep("27-28. Wait Master-Detail History modal + Toggle OFF + verify disk & port closed");
    await waitForFile(milestone("14-history-master-detail.png"), p1.child, p1.getLog, 60_000);
    await waitForFile(milestone("15-api-off.png"), p1.child, p1.getLog, 30_000);
    const p1Code = await p1.exitPromise;
    assert.equal(p1Code, 0, `Phase 1 nsh test exited with code ${p1Code}\n${p1.getLog()}`);

    assert.equal(fs.existsSync(skillFile), false, "SKILL.md should be deleted after uninstall");
    assert.equal(fs.existsSync(path.join(homeDir, "custom-skills", "aitoolplus", "SKILL.md")), true);

    let stillReachable = false;
    try {
      await rawHttpCall(API_PORT, "GET", "/api/ai/health");
      stillReachable = true;
    } catch {
      stillReachable = false;
    }
    assert.equal(stillReachable, false, "API port should be closed after toggle OFF");
    console.log("Phase 1 (all domains + Master-Detail History) PASSED!");

    // =========================================================================
    // PHASE 2: Restart auto-start persistence when `ai_api_enabled: true`
    // =========================================================================
    logStep("29. Phase 2: Restart auto-start persistence (`ai_api_enabled: true`)");
    const curSettings = JSON.parse(fs.readFileSync(settingsFile, "utf8"));
    curSettings.ai_api_enabled = true;
    fs.writeFileSync(settingsFile, JSON.stringify(curSettings, null, 2), "utf8");

    const p2 = spawnNshTest("scratch/ai_api_autostart.test.tsx", env);
    activeChild = p2.child;
    await waitForFile(milestone("16-autostart-on.png"), p2.child, p2.getLog, 120_000);
    const bootHealth = await rawHttpCall(API_PORT, "GET", "/api/ai/health");
    assert.equal(bootHealth.status, 200);
    assert.equal(bootHealth.body.data.service, "aitoolplus");
    const p2Code = await p2.exitPromise;
    assert.equal(p2Code, 0, `Phase 2 nsh test exited with code ${p2Code}\n${p2.getLog()}`);
    console.log("Phase 2 (restart auto-start) PASSED!");

    console.log("\nALL REAL-WINDOW E2E PHASES PASSED (56+ capabilities, Master-Detail History, Auto-Start)!");
  } finally {
    if (activeChild) killTree(activeChild.pid);
    try {
      mockSrv.server.close();
    } catch {
      // ignore
    }
    await sleep(300);
    try {
      fs.rmSync(TSX_FILE, { force: true });
      fs.rmSync(TSX_BOOT_FILE, { force: true });
      fs.rmSync(SYNC_DIR, { recursive: true, force: true });
      fs.rmSync(tmpRoot, { recursive: true, force: true });
    } catch {
      // ignore Windows handle release delay
    }
  }
}

main().catch((err) => {
  console.error("\nE2E TEST FAILED:", err);
  process.exit(1);
});
