import { expect, open, test } from "nsh/test";

function checkHorizontalOverflow(
  nodes: Array<{
    type: string;
    testID?: string;
    frame: { x: number; y: number; width: number; height: number };
    hidden: boolean;
    children: unknown[];
  }>,
  viewportW: number,
  violations: string[],
) {
  const tol = 1.5;
  for (const node of nodes) {
    if (node.hidden || node.frame.width <= 0 || node.frame.height <= 0) continue;
    const right = node.frame.x + node.frame.width;
    if (node.frame.x < -tol || right > viewportW + tol) {
      violations.push(
        `${node.type} testID=${node.testID ?? ""} x=[${node.frame.x.toFixed(1)}..${right.toFixed(1)}] > ${viewportW}`,
      );
    }
    if (Array.isArray(node.children) && node.children.length > 0) {
      checkHorizontalOverflow(node.children as typeof nodes, viewportW, violations);
    }
  }
}

async function assertCentered(
  app: Awaited<ReturnType<typeof open>>,
  parentSel: string,
  childSel: string,
) {
  const parent = await app.layout(parentSel);
  const child = await app.layout(childSel);
  expect(parent).not.toBeNull();
  expect(child).not.toBeNull();
  if (parent && child) {
    const pCy = parent.y + parent.height / 2;
    const cCy = child.y + child.height / 2;
    expect(Math.abs(pCy - cCy)).toBeLessThanOrEqual(2.5);
  }
}

function isUnsupportedError(err: unknown): boolean {
  const msg = err instanceof Error ? err.message : String(err);
  return (
    msg.includes("unsupported") ||
    msg.includes("ERR_NSH_TEST_UNSUPPORTED") ||
    msg.includes("needs a real platform")
  );
}

async function checkTreeIfSupported(
  app: Awaited<ReturnType<typeof open>>,
  viewportW: number,
) {
  let tree: unknown;
  try {
    tree = await app.layoutTree();
  } catch (err) {
    if (isUnsupportedError(err)) return;
    throw err;
  }
  const violations: string[] = [];
  checkHorizontalOverflow(tree as never, viewportW, violations);
  expect(violations).toEqual([]);
}

async function saveScreenshotIfSupported(
  app: Awaited<ReturnType<typeof open>>,
  path: string,
) {
  try {
    await app.screenshot(path);
  } catch (err) {
    if (isUnsupportedError(err)) return;
    throw err;
  }
}

test("Provider dialogs and Antigravity parity screenshots", async () => {
  const app = await open(".", {
    platform: "windows",
    width: 1180,
    height: 760,
    colorScheme: "dark",
  });

  await app.waitFor("id:sidebar");
  await app.waitFor("id:topbar-title");
  await assertCentered(app, "id:sidebar-brand", "id:sidebar-brand-text");
  await assertCentered(app, "id:topbar", "id:topbar-title");
  await checkTreeIfSupported(app, 1180);

  // Claude Provider Dialog: Tab 1 (Connection & Models) + Tab 2 (Network, Headers & Billing)
  await app.press("id:nav-claude_code");
  await app.waitFor("id:prov-add");
  await app.press("id:prov-add");
  await app.waitFor("id:provider-dialog");
  await new Promise((r) => setTimeout(r, 150));
  await saveScreenshotIfSupported(app, "screenshots/provider_dialog_dark.png");

  await app.press("id:prov-dlg-tab-1");
  await new Promise((r) => setTimeout(r, 150));
  await saveScreenshotIfSupported(app, "screenshots/provider_dialog_advanced_dark.png");

  await app.press("id:prov-dlg-cancel");
  await new Promise((r) => setTimeout(r, 100));

  // Edit seeded Claude provider (presets collapsed -> credentials & 5-role table visible above fold!)
  if (app.shows("id:prov-edit-openrouter-proxy")) {
    await app.press("id:prov-edit-openrouter-proxy");
    await app.waitFor("id:provider-dialog");
    await new Promise((r) => setTimeout(r, 150));
    await saveScreenshotIfSupported(app, "screenshots/provider_dialog_edit_dark.png");
    await app.press("id:prov-dlg-cancel");
    await new Promise((r) => setTimeout(r, 100));
  }

  // Pi Provider Dialog (New + Edit seeded Pi provider with models visible above fold)
  await app.press("id:nav-pi");
  await app.waitFor("id:pi-model-settings-card");
  await saveScreenshotIfSupported(app, "screenshots/pi_providers_dark.png");
  await app.press("id:prov-add");
  await app.waitFor("id:provider-dialog");
  await new Promise((r) => setTimeout(r, 150));
  await saveScreenshotIfSupported(app, "screenshots/provider_dialog_pi_dark.png");
  await app.press("id:prov-dlg-cancel");
  await new Promise((r) => setTimeout(r, 100));

  if (app.shows("id:prov-edit-pi-openrouter")) {
    await app.press("id:prov-edit-pi-openrouter");
    await app.waitFor("id:provider-dialog");
    await new Promise((r) => setTimeout(r, 150));
    await saveScreenshotIfSupported(app, "screenshots/provider_dialog_pi_edit_dark.png");
    await app.press("id:prov-dlg-cancel");
    await new Promise((r) => setTimeout(r, 100));
  }

  // OpenCode providers
  await app.press("id:nav-opencode");
  await app.waitFor("id:opencode-model-settings-card");
  await saveScreenshotIfSupported(app, "screenshots/opencode_providers_dark.png");

  // Antigravity main page + Add Account modal + Details modal + Sessions tab
  await app.press("id:nav-antigravity");
  await app.waitFor("id:ag-tier-tab-1");
  await new Promise((r) => setTimeout(r, 350));
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/antigravity_dark.png");

  // Open Details modal if seeded account `pro-1` exists
  if (app.shows("id:ag-details-btn-pro-1")) {
    await app.press("id:ag-details-btn-pro-1");
    await app.waitFor("id:ag-details-dialog");
    await new Promise((r) => setTimeout(r, 150));
    await saveScreenshotIfSupported(app, "screenshots/antigravity_details_dark.png");
    await app.press("id:ag-details-dialog >> role:button[Close]").catch(async () => {
      await app.press("id:ag-details-dialog >> role:button[关闭]").catch(() => {});
    });
    await new Promise((r) => setTimeout(r, 100));
  }

  // Antigravity Sessions tab
  if (app.shows("id:ag-page-tab-1")) {
    await app.press("id:ag-page-tab-1");
    await new Promise((r) => setTimeout(r, 250));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/antigravity_sessions_dark.png");
    await app.press("id:ag-page-tab-0");
    await new Promise((r) => setTimeout(r, 100));
  }

  await app.press("id:ag-add");
  await app.waitFor("id:ag-add-dialog");
  await new Promise((r) => setTimeout(r, 150));
  await saveScreenshotIfSupported(app, "screenshots/antigravity_add_modal_dark.png");
});

test("Core shell pages and light/dark theme screenshots", async () => {
  const app = await open(".", {
    platform: "windows",
    width: 1180,
    height: 760,
    colorScheme: "dark",
  });

  await app.waitFor("id:sidebar");
  await assertCentered(app, "id:nav-settings", "id:nav-label-settings");
  await assertCentered(app, "id:nav-apps", "id:nav-label-apps");

  await app.press("id:nav-claude_code");
  await app.waitFor("id:prov-add");
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/providers_dark.png");

  // Claude Code tool sub-tabs: Prompts, Runtime, Plugins, Sessions & Session Detail
  if (app.shows("id:tool-tab-1")) {
    await app.press("id:tool-tab-1");
    await new Promise((r) => setTimeout(r, 200));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/tool_prompts_dark.png");
  }
  if (app.shows("id:tool-tab-2")) {
    await app.press("id:tool-tab-2");
    await new Promise((r) => setTimeout(r, 200));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/tool_runtime_dark.png");
  }
  if (app.shows("id:tool-tab-3")) {
    await app.press("id:tool-tab-3");
    await new Promise((r) => setTimeout(r, 250));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/tool_plugins_dark.png");
  }
  if (app.shows("id:tool-tab-5")) {
    await app.press("id:tool-tab-5");
    await new Promise((r) => setTimeout(r, 350));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/tool_sessions_dark.png");
    if (app.shows("text:Renamed Sidecar Title")) {
      await app.press("text:Renamed Sidecar Title");
      await app.waitFor("id:session-back");
      await new Promise((r) => setTimeout(r, 250));
      await checkTreeIfSupported(app, 1180);
      await saveScreenshotIfSupported(app, "screenshots/tool_session_detail_dark.png");
      await app.press("id:session-back");
      await new Promise((r) => setTimeout(r, 150));
    }
  }
  await app.press("id:tool-tab-0");
  await new Promise((r) => setTimeout(r, 100));

  await app.press("id:nav-usage");
  await app.waitFor("id:usage-chart-card");
  await new Promise((r) => setTimeout(r, 300));
  // Switch to Last 30 Days via Date Range Picker popover so daily trend chart is audited visually
  await app.press("id:usage-range-select");
  await app.waitFor("id:usage-date-picker-popover").catch(() => {});
  await app.press("text:近 30 天").catch(async () => {
    await app.press("text:Last 30 Days").catch(() => {});
  });
  await new Promise((r) => setTimeout(r, 300));
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/usage_dark.png");

  // Capture Usage Pricing tab (models.dev sync, unpriced banner, global defaults, virtualized rules)
  await app.press("id:usage-subtab-tab-3");
  await new Promise((r) => setTimeout(r, 300));
  if (app.shows("id:toast-banner")) {
    await app.press("label:Dismiss").catch(() => {});
    await new Promise((r) => setTimeout(r, 100));
  }
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/usage_pricing_dark.png");
  await app.press("id:usage-subtab-tab-0");
  await new Promise((r) => setTimeout(r, 150));

  // Capture Usage Bar chart explicitly (populated when seeded) + hovered column highlight
  await app.press("id:usage-type-tab-0");
  await new Promise((r) => setTimeout(r, 200));
  await saveScreenshotIfSupported(app, "screenshots/usage_populated_dark.png");
  if (app.shows("id:usage-trend-plot")) {
    await app.hover("id:usage-trend-plot").catch(() => {});
    await new Promise((r) => setTimeout(r, 200));
    await saveScreenshotIfSupported(app, "screenshots/usage_bar_hover_dark.png");
  }

  // Capture 53-week Usage Heatmap + inline Day Drilldown Drawer
  await app.press("id:usage-range-select");
  await app.waitFor("id:usage-date-picker-popover").catch(() => {});
  await app.press("text:全部").catch(async () => {
    await app.press("text:All Time").catch(() => {});
  });
  await app.waitFor("id:usage-heatmap").catch(() => {});
  await new Promise((r) => setTimeout(r, 350));
  if (app.shows("id:usage-heatmap-today")) {
    await app.press("id:usage-heatmap-today");
    await app.waitFor("id:usage-heatmap-drawer").catch(() => {});
    await new Promise((r) => setTimeout(r, 250));
  }
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/usage_heatmap_dark.png");

  // Capture Usage Settings Drawer
  await app.press("id:usage-settings-btn");
  await app.waitFor("id:usage-settings-drawer").catch(() => {});
  await new Promise((r) => setTimeout(r, 250));
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/usage_settings_drawer_dark.png");
  await app.press("text:完成").catch(async () => {
    await app.press("text:Done").catch(() => {});
  });
  await new Promise((r) => setTimeout(r, 150));

  await app.press("id:nav-gateway");
  await app.waitFor("id:gw-toggle");
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/gateway_dark.png");
  if (app.shows("id:gw-tab-1")) {
    await app.press("id:gw-tab-1");
    await new Promise((r) => setTimeout(r, 150));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/gateway_failover_dark.png");
  }
  if (app.shows("id:gw-tab-2")) {
    await app.press("id:gw-tab-2");
    await new Promise((r) => setTimeout(r, 150));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/gateway_requests_dark.png");
  }
  if (app.shows("id:gw-tab-3")) {
    await app.press("id:gw-tab-3");
    await new Promise((r) => setTimeout(r, 150));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/gateway_settings_dark.png");
  }

  await app.press("id:nav-mcp");
  await app.waitFor("id:mcp-add");
  await new Promise((r) => setTimeout(r, 150));
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/mcp_dark.png");
  if (app.shows("id:mcp-card-srv-fs")) {
    await app.press("id:mcp-card-srv-fs");
    await app.waitFor("id:mcp-drawer");
    await new Promise((r) => setTimeout(r, 150));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/mcp_drawer_dark.png");
    await app.press("id:mcp-drawer >> role:button[Close]").catch(async () => {
      await app.press("id:mcp-drawer >> role:button[关闭]").catch(() => {});
    });
    await new Promise((r) => setTimeout(r, 100));
  }
  if (app.shows("id:mcp-card-srv-fs >> label:Edit MCP server")) {
    await app.press("id:mcp-card-srv-fs >> label:Edit MCP server");
    await app.waitFor("id:mcp-edit-dialog");
    await new Promise((r) => setTimeout(r, 150));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/mcp_edit_modal_dark.png");
    await app.press("id:mcp-edit-dialog >> role:button[Cancel]").catch(async () => {
      await app.press("id:mcp-edit-dialog >> role:button[取消]").catch(() => {});
    });
    await new Promise((r) => setTimeout(r, 100));
  }

  await app.press("id:nav-skills");
  await app.waitFor("id:skill-search");
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/skills_dark.png");

  // Skills Discover / Store: skills.sh + Repositories (hover selected chip to verify no white-on-white!)
  await app.press("id:skills-tab-1");
  await app.waitFor("id:skill-store-search");
  await new Promise((r) => setTimeout(r, 200));
  await app.hover("text:热门精选").catch(() => {});
  await new Promise((r) => setTimeout(r, 100));
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/skills_store_dark.png");

  await app.press("id:store-source-tab-0");
  await app.waitFor("id:store-manage-repos-btn");
  await new Promise((r) => setTimeout(r, 200));
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/skills_repos_dark.png");

  await app.press("id:skills-tab-0");
  await app.waitFor("id:skill-search");
  await new Promise((r) => setTimeout(r, 150));

  if (app.shows("id:skill-card-demo-skill")) {
    await app.press("Demo Skill");
    await app.waitFor("id:skill-detail-dialog");
    await new Promise((r) => setTimeout(r, 150));
    await saveScreenshotIfSupported(app, "screenshots/skills_drawer_dark.png");
    await app.press("id:skill-detail-dialog >> role:button[Close]").catch(async () => {
      await app.press("label:关闭").catch(() => {});
    });
    await new Promise((r) => setTimeout(r, 100));
  }

  await app.press("id:nav-apps");
  await app.waitFor("id:topbar-title");
  await new Promise((r) => setTimeout(r, 500));
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/apps_dark.png");
});

test("Settings tabs and light theme screenshots", async () => {
  const app = await open(".", {
    platform: "windows",
    width: 1180,
    height: 760,
    colorScheme: "dark",
  });

  await app.waitFor("id:sidebar");
  await app.press("id:nav-settings");
  await app.waitFor("id:theme-mode-tab-2");
  await app.press("id:theme-mode-tab-2");
  if (app.shows("id:toast-banner")) {
    await app.press("label:Dismiss");
  }
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/settings_dark.png");

  await app.press("id:settings-tab-1");
  await new Promise((r) => setTimeout(r, 150));
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/settings_import_dark.png");

  await app.press("id:settings-tab-2");
  await new Promise((r) => setTimeout(r, 150));
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/settings_backup_dark.png");

  if (app.shows("id:backup-transport-tab-1")) {
    await app.press("id:backup-transport-tab-1");
    await new Promise((r) => setTimeout(r, 150));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/settings_webdav_dark.png");
  }
  if (app.shows("id:backup-transport-tab-2")) {
    await app.press("id:backup-transport-tab-2");
    await new Promise((r) => setTimeout(r, 150));
    await checkTreeIfSupported(app, 1180);
    await saveScreenshotIfSupported(app, "screenshots/settings_s3_dark.png");
  }

  await app.press("id:settings-tab-3");
  await new Promise((r) => setTimeout(r, 150));
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/settings_advanced_dark.png");

  await app.press("id:settings-tab-4");
  await new Promise((r) => setTimeout(r, 150));
  await checkTreeIfSupported(app, 1180);
  await saveScreenshotIfSupported(app, "screenshots/settings_about_dark.png");

  // Light mode pass
  await app.press("id:settings-tab-0");
  await app.waitFor("id:theme-mode-tab-1");
  await app.press("id:theme-mode-tab-1");
  if (app.shows("id:toast-banner")) {
    await app.press("label:Dismiss");
  }
  await saveScreenshotIfSupported(app, "screenshots/settings_light.png");

  await app.press("id:nav-claude_code");
  await app.waitFor("id:prov-add");
  await saveScreenshotIfSupported(app, "screenshots/providers_light.png");

  await app.press("id:nav-usage");
  await app.waitFor("id:usage-chart-card");
  await new Promise((r) => setTimeout(r, 250));
  await saveScreenshotIfSupported(app, "screenshots/usage_light.png");

  // Switch chart to Area mode in light theme to verify area + line marks render cleanly
  await app.press("id:usage-type-tab-1");
  await new Promise((r) => setTimeout(r, 250));
  await saveScreenshotIfSupported(app, "screenshots/usage_area_light.png");
});
