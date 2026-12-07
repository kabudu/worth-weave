import { expect, test, type Page } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import process from "node:process";

async function mockPortfolio(page: Page, partial = false) {
  await page.addInitScript((partial) => {
    const accountId = "11111111-1111-4111-8111-111111111111";
    const tradingAccountId = "22222222-2222-4222-8222-222222222222";
    const holding = (symbol: string, asset_class: string, name: string, broker = "ibkr") => ({
      account_id: broker === "ibkr" ? accountId : tradingAccountId,
      account_name: broker === "ibkr" ? "IBKR ISA" : "Trading 212 Invest",
      broker, instrument_id: symbol,
      symbol, name, asset_class, sector: null, geography: null, quantity: "10",
      cost_basis: "50", average_cost: "5", currency: "USD", cost_basis_complete: true,
    });
    const holdings = [holding("OPEN", "STK", "Opendoor Technologies"), holding("OPENW", "WAR", "OPEN warrant"), holding("OTHER", "ETF", "Global Equity Fund", "trading_212")];
    const valuation = {
      reporting_currency: "USD", total_value: partial ? "300" : "1000", valuation_complete: !partial,
      valued_holding_count: partial ? 2 : 3, missing_price_count: partial ? 1 : 0, missing_fx_count: 0,
      stale_price_count: 0, stale_fx_count: 0, total_gain_loss: partial ? null : "200",
      holdings: holdings.map((item, index) => ({
        holding: item, price: partial && index === 2 ? null : { instrument_id: item.instrument_id, price: "25", currency: "USD", as_of: "2026-09-23", source: "manual", stale: false },
        market_value: ["250", "50", partial ? null : "700"][index], reporting_value: ["250", "50", partial ? null : "700"][index],
        reporting_currency: "USD", reporting_cost_basis: "50", gain_loss: index === 2 ? (partial ? null : "-20") : index ? "0" : "200",
      })),
    };
    const invoke = async (command: string) => {
      if (command === "get_settings") return { reporting_currency: "USD", onboarding_complete: true, ai_onboarding_complete: true, ai_runtime: null, ai_model: null, ai_endpoint: null };
      if (command === "list_currencies") return [{ code: "USD", name: "US dollar", symbol: "$" }];
      if (command === "portfolio_summary") return { reporting_currency: "USD", account_count: 2, import_count: 3, data_status: "current" };
      if (command === "list_accounts") return [{ id: accountId, broker: "ibkr", jurisdiction: "US", account_type: "individual_brokerage", display_name: "IBKR ISA", base_currency: "USD" }, { id: tradingAccountId, broker: "trading_212", jurisdiction: "GB", account_type: "invest", display_name: "Trading 212 Invest", base_currency: "USD" }];
      if (command === "list_holdings") return holdings;
      if (command === "portfolio_valuation") return valuation;
      if (command === "portfolio_total_return") return { reporting_currency: "USD", coverage_start: null, coverage_end: null, status: "unavailable", realized_gain_loss: null, unrealized_gain_loss: null, dividends: null, interest: null, fees: null, taxes: null, fx_impact: null, attributed_subtotal: null, total_return: null, notes: [] };
      if (command === "portfolio_allocation") return { reporting_currency: "USD", by_account: [], by_currency: [], by_platform: [], by_asset_class: [], by_sector: [], by_geography: [] };
      if (command === "portfolio_performance_history") return { reporting_currency: "USD", scope: "all", coverage: "partial", points: [] };
      if (command === "refresh_portfolio_history") return { requested: 0, updated: 0, unavailable: 0, source: "test" };
      return [];
    };
    Object.assign(window, { __TAURI_INTERNALS__: { invoke } });
  }, partial);
}

async function capture(page: Page, name: string) {
  if (process.env.WORTHWEAVE_QA_SCREENSHOTS) {
    await page.evaluate(() => document.fonts.ready);
    await page.screenshot({ path: `${process.env.WORTHWEAVE_QA_SCREENSHOTS}/${name}.png` });
  }
}

test("shows IBKR stock weight and excludes warrants", async ({ page }) => {
  await mockPortfolio(page);
  await page.goto("/");
  await expect(page.getByText("3 of 3 holdings valued")).toBeVisible();
  await expect(page.getByText("2 accounts · 3 files imported")).toBeVisible();
  await expect(page.getByRole("button", { name: "Update prices" })).toHaveCount(0);
  await capture(page, "overview-desktop");
  await page.getByRole("button", { name: "Portfolio", exact: true }).click();
  const table = page.locator(".portfolio-content");
  await expect(table.getByRole("row").filter({ hasText: "OPEN" }).first()).toContainText("25.00%");
  await expect(table.getByRole("row").filter({ hasText: "OPENW" })).toContainText("\u2014");
  await capture(page, "holdings-desktop");
  expect((await new AxeBuilder({ page }).include(".holdings-section").analyze()).violations).toEqual([]);
  const provider = page.getByRole("combobox", { name: "Provider", exact: true });
  const account = page.getByRole("combobox", { name: "Account", exact: true });
  await provider.selectOption("ibkr");
  await account.selectOption({ label: "IBKR ISA" });
  await expect(page.getByRole("combobox", { name: "Chart scope" })).toHaveValue("account:11111111-1111-4111-8111-111111111111");
  await provider.selectOption("trading_212");
  await expect(account).toHaveValue("all");
  await expect(table.getByRole("row").filter({ hasText: "Global Equity Fund" })).toBeVisible();
});

test("keeps partial valuation, mobile navigation and holding details actionable", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mockPortfolio(page, true);
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Valued so far" })).toBeVisible();
  await expect(page.getByText("2 of 3 holdings valued")).toBeVisible();
  await capture(page, "overview-mobile-partial");
  await page.getByRole("button", { name: "Update prices" }).click();
  await expect(page.getByRole("heading", { name: /prices, exchange rates/i })).toBeVisible();
  await page.getByRole("button", { name: "Close market data" }).click();

  const nav = page.getByRole("navigation", { name: "Primary navigation" });
  await expect(nav.getByRole("button")).toHaveText(["⌁Overview", "◈Portfolio", "↗Activity", "⋯More"]);
  const more = nav.getByRole("button", { name: "More" });
  await more.click();
  await expect(nav.getByRole("button", { name: "Settings" })).toBeVisible();
  await capture(page, "navigation-mobile");
  await nav.getByRole("button", { name: "Insights" }).click();
  await expect(page.getByRole("heading", { name: "Ask about your portfolio" })).toBeVisible();
  await expect(more).toHaveAttribute("aria-expanded", "false");

  await nav.getByRole("button", { name: "Portfolio" }).click();
  const filter = page.getByRole("button", { name: "Filter", exact: true });
  const provider = page.getByRole("combobox", { name: "Provider", exact: true });
  await expect(page.locator("#holdings-filters")).toBeHidden();
  await capture(page, "holdings-mobile");
  await filter.click();
  await provider.selectOption("ibkr");
  await expect(page.getByRole("button", { name: "Filter (1)", exact: true })).toBeVisible();
  await capture(page, "holdings-mobile-filters");
  await page.getByRole("button", { name: "Filter (1)", exact: true }).click();
  await page.getByRole("searchbox", { name: "Search holdings" }).fill("Opendoor");
  const holding = page.getByRole("button", { name: "Opendoor Technologies OPEN" });
  await holding.click();
  await expect(holding).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByText("Quantity", { exact: true })).toBeVisible();
  await expect(page.locator(".holding-details").getByText("IBKR ISA", { exact: true })).toBeVisible();
  await expect(page.getByRole("columnheader", { name: "Portfolio %" })).toBeHidden();
  await capture(page, "holdings-mobile-details");
  expect((await new AxeBuilder({ page }).include(".sidebar").include(".holdings-section").analyze()).violations).toEqual([]);
  await page.setViewportSize({ width: 320, height: 700 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
  expect(await page.locator(".portfolio-content").evaluate((table) => table.scrollWidth)).toBe(await page.locator(".portfolio-content").evaluate((table) => table.clientWidth));
});
