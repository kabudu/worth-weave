import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import process from "node:process";

for (const { width, height } of [{ width: 960, height: 760 }, { width: 390, height: 844 }]) {
  test(`Robinhood UK PDF and US CSV imports at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await page.addInitScript(() => {
      const uk = { id: "00000000-0000-4000-8000-000000000001", broker: "robinhood", jurisdiction: "GB", account_type: "stocks_and_shares_isa", display_name: "Robinhood UK ISA", base_currency: "GBP" };
      const us = { ...uk, id: "00000000-0000-4000-8000-000000000002", jurisdiction: "US", account_type: "roth_ira", display_name: "Robinhood Roth IRA", base_currency: "USD" };
      const holding = { account_id: us.id, account_name: us.display_name, broker: "robinhood", instrument_id: "robinhood:US:EXMP", symbol: "EXMP", name: "Example Company", asset_class: null, sector: null, geography: null, quantity: "1.25", cost_basis: "50", average_cost: "40", currency: "USD", cost_basis_complete: true };
      const accounts = [uk];
      let picked = false;
      let imported = false;
      const invoke = async (command: string, args?: Record<string, unknown>) => {
        if (command === "get_settings") return { reporting_currency: "USD", onboarding_complete: true, ai_onboarding_complete: true, ai_runtime: null, ai_model: null, ai_endpoint: null };
        if (command === "list_currencies") return [{ code: "USD", name: "US dollar", symbol: "$" }];
        if (command === "list_accounts") return accounts;
        if (command === "create_account") {
          if (JSON.stringify(args?.input) !== JSON.stringify({ broker: "robinhood", jurisdiction: "US", account_type: "roth_ira", display_name: us.display_name })) throw "Unexpected account configuration";
          accounts.push(us);
          return us;
        }
        if (command === "plugin:dialog|open") {
          const filters = (args?.options as { filters?: Array<{ extensions: string[] }> } | undefined)?.filters;
          if (filters?.[0]?.extensions[0] === "pdf") return ["/tmp/robinhood-uk.pdf"];
          const filePath = picked ? "/tmp/robinhood-activity.csv" : "/tmp/unsupported.csv";
          picked = true;
          return [filePath];
        }
        if (command === "import_broker_file") {
          if (args?.filePath === "/tmp/robinhood-uk.pdf") {
            if (args.accountId !== uk.id || args.confirmedAccountType !== "stocks_and_shares_isa") throw "Unexpected UK import destination";
            return {
              batch_id: "00000000-0000-4000-8000-000000000004", coverage_start: "2026-01-01", coverage_end: "2026-01-31", events_added: 0, warnings: [],
              statement: { positions: 1, closing_cash: [
                { label: "GBP Cash Balance", currency: "GBP", amount: "12.5" },
                { label: "Pending GBP Conversion", currency: "USD", amount: "5" },
              ] },
            };
          }
          if (args?.accountId !== us.id || args.confirmedAccountType !== "roth_ira") throw "Unexpected import destination";
          if (args.filePath === "/tmp/unsupported.csv") throw "CSV export is invalid: Robinhood row 3: unsupported transaction code MERGER; no rows from this file were imported";
          const count = imported ? 0 : 2;
          imported = true;
          return { batch_id: "00000000-0000-4000-8000-000000000003", coverage_start: "2026-01-02", coverage_end: "2026-01-03", events_added: count, warnings: ["Robinhood activity reports contain trade history but no current positions or quotes. Import your full history for holdings and use market data for current values."] };
        }
        if (command === "portfolio_summary") return { reporting_currency: "USD", account_count: accounts.length, import_count: imported ? 1 : 0, data_status: imported ? "partial" : "awaiting_imports" };
        if (command === "list_holdings") return imported ? [holding] : [];
        if (command === "portfolio_valuation") return {
          reporting_currency: "USD", total_value: null, valuation_complete: !imported, valued_holding_count: 0,
          missing_price_count: imported ? 1 : 0, missing_fx_count: 0, stale_price_count: 0, stale_fx_count: 0, total_gain_loss: null,
          holdings: imported ? [{ holding, price: null, market_value: null, reporting_value: null, reporting_currency: "USD", reporting_cost_basis: "50", gain_loss: null }] : [],
        };
        if (command === "portfolio_total_return") return { reporting_currency: "USD", coverage_start: null, coverage_end: null, status: "unavailable", realized_gain_loss: null, unrealized_gain_loss: null, dividends: null, interest: null, fees: null, taxes: null, fx_impact: null, attributed_subtotal: null, total_return: null, notes: [] };
        if (command === "portfolio_allocation") return { reporting_currency: "USD", by_account: [], by_currency: [], by_platform: [], by_asset_class: [], by_sector: [], by_geography: [] };
        if (command === "portfolio_performance_history") return { reporting_currency: "USD", scope: "all", coverage: "partial", points: [] };
        return [];
      };
      Object.assign(window, { __TAURI_INTERNALS__: { invoke } });
    });

    async function capture(state: string) {
      if (process.env.WORTHWEAVE_QA_SCREENSHOTS) {
        await page.evaluate(() => document.fonts.ready);
        await page.screenshot({ path: `${process.env.WORTHWEAVE_QA_SCREENSHOTS}/${width}-${state}.png` });
      }
    }
    async function auditDialog() {
      const violations = (await new AxeBuilder({ page }).include(".import-dialog").analyze()).violations;
      expect(violations.map(({ id, nodes }) => ({ id, targets: nodes.map(({ target }) => target) }))).toEqual([]);
    }

    await page.goto("/");
    const openImport = page.getByRole("button", { name: "Import data" });
    await openImport.click();
    const dialog = page.getByRole("dialog", { name: "Import account history" });
    await expect(dialog.getByRole("heading", { name: "Choose a monthly PDF statement" })).toBeVisible();
    await dialog.getByRole("button", { name: /choose pdf files/i }).click();
    await dialog.getByRole("button", { name: "Import file" }).click();
    await expect(dialog.getByRole("heading", { name: "Statement processed" })).toBeVisible();
    await expect(dialog.getByText("£12.50")).toBeVisible();
    await expect(dialog.getByText("$5.00")).toBeVisible();
    await capture("uk-pdf-complete");
    await auditDialog();
    await dialog.getByRole("button", { name: "Done" }).click();
    await openImport.click();
    await dialog.getByRole("combobox", { name: "Broker", exact: true }).selectOption("robinhood");
    await dialog.getByRole("combobox", { name: "Region", exact: true }).selectOption("US");
    await dialog.getByRole("combobox", { name: "Account type", exact: true }).selectOption("roth_ira");
    await capture("account-setup");
    await dialog.getByRole("button", { name: "Create account" }).click();
    await expect(dialog.getByText(/export the full account activity history/i)).toBeVisible();
    await expect(dialog.getByRole("combobox", { name: "Import into" })).toHaveValue("00000000-0000-4000-8000-000000000002");
    await capture("choose-file");
    await dialog.getByRole("button", { name: /choose csv files/i }).click();
    await dialog.getByRole("button", { name: "Import file" }).click();
    await expect(dialog.getByRole("alert")).toContainText("unsupported.csv: CSV export is invalid");
    await capture("rejected");
    await auditDialog();

    await dialog.getByRole("button", { name: /unsupported\.csv/i }).click();
    await dialog.getByRole("button", { name: "Import file" }).click();
    await expect(dialog.getByRole("heading", { name: "Import complete" })).toBeVisible();
    await expect(dialog.getByText("2 transactions and cash events added.")).toBeVisible();
    await capture("complete");
    await auditDialog();
    await dialog.getByRole("button", { name: "Done" }).click();

    await expect(page.getByText("0 of 1 holding valued")).toBeVisible();
    await openImport.click();
    await expect(dialog.getByRole("button", { name: "Import file" })).toBeDisabled();
    await dialog.getByRole("button", { name: /choose csv files/i }).click();
    await dialog.getByRole("button", { name: "Import file" }).click();
    await expect(dialog.getByRole("heading", { name: "Import checked" })).toBeVisible();
    await expect(dialog.getByText("No new transactions were added.")).toBeVisible();
    await dialog.getByRole("button", { name: "Done" }).click();

    await page.getByRole("button", { name: "View portfolio" }).click();
    await page.getByRole("button", { name: "Example Company EXMP" }).click();
    await expect(page.getByText("1.25", { exact: true })).toBeVisible();
    await expect(page.locator(".holding-details").getByText("Robinhood Roth IRA", { exact: true })).toBeVisible();
    await capture("holding");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  });
}
