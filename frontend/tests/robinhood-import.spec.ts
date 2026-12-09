import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import process from "node:process";

for (const { width, height } of [{ width: 960, height: 760 }, { width: 390, height: 844 }]) {
  test(`Robinhood UK ISA and brokerage PDF imports at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await page.addInitScript(() => {
      const uk = { id: "00000000-0000-4000-8000-000000000001", broker: "robinhood", jurisdiction: "GB", account_type: "stocks_and_shares_isa", display_name: "Robinhood UK ISA", base_currency: "GBP" };
      const brokerage = { ...uk, id: "00000000-0000-4000-8000-000000000002", account_type: "individual_brokerage", display_name: "Robinhood UK Brokerage" };
      const accounts = [uk, brokerage];
      let nextFile = 0;
      const invoke = async (command: string, args?: Record<string, unknown>) => {
        if (command === "get_settings") return { reporting_currency: "USD", onboarding_complete: true, ai_onboarding_complete: true, ai_runtime: null, ai_model: null, ai_endpoint: null };
        if (command === "list_currencies") return [{ code: "USD", name: "US dollar", symbol: "$" }];
        if (command === "list_accounts") return accounts;
        if (command === "plugin:dialog|open") {
          const filters = (args?.options as { filters?: Array<{ extensions: string[] }> } | undefined)?.filters;
          if (filters?.[0]?.extensions[0] !== "pdf") throw "Expected the PDF file filter";
          return [[
            "/tmp/robinhood-isa.pdf",
            "/tmp/robinhood-isa.pdf",
            "/tmp/robinhood-brokerage.pdf",
          ][nextFile++]];
        }
        if (command === "import_broker_file") {
          const importedIsa = args?.filePath === "/tmp/robinhood-isa.pdf";
          const destination = importedIsa ? uk : brokerage;
          if (args?.accountId !== destination.id || args.confirmedAccountType !== destination.account_type) {
            throw "Robinhood UK statement is invalid: the statement account type does not match the destination account";
          }
          return {
            batch_id: "00000000-0000-4000-8000-000000000004", coverage_start: "2026-01-01", coverage_end: "2026-01-31", events_added: importedIsa ? 0 : 1, warnings: [],
            statement: { positions: importedIsa ? 1 : 0, closing_cash: [
              { label: "GBP Cash Balance", currency: "GBP", amount: "12.5" },
              { label: importedIsa ? "Pending GBP Conversion" : "USD Cash Balance", currency: "USD", amount: "5" },
            ], reported_tables: importedIsa ? [] : [{
              title: "FX activity", columns: ["Description", "Debit", "Credit"],
              rows: [["GBP to USD conversion", "£25.00", "$31.88"]], totals: ["Total", "£25.00", "$31.88"],
            }] },
          };
        }
        if (command === "portfolio_summary") return { reporting_currency: "USD", account_count: accounts.length, import_count: 0, data_status: "awaiting_imports" };
        if (command === "portfolio_valuation") return {
          reporting_currency: "USD", total_value: null, valuation_complete: true, valued_holding_count: 0,
          missing_price_count: 0, missing_fx_count: 0, stale_price_count: 0, stale_fx_count: 0, total_gain_loss: null, holdings: [],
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
    await dialog.getByRole("combobox", { name: "Import into" }).selectOption({ label: "Robinhood UK Brokerage" });
    await expect(dialog.getByRole("button", { name: "Import file" })).toBeDisabled();
    await dialog.getByRole("button", { name: /choose pdf files/i }).click();
    await dialog.getByRole("button", { name: "Import file" }).click();
    await expect(dialog.getByRole("alert")).toContainText("the statement account type does not match");
    await auditDialog();

    await dialog.getByRole("button", { name: /robinhood-isa\.pdf/i }).click();
    await dialog.getByRole("button", { name: "Import file" }).click();
    await expect(dialog.getByRole("heading", { name: "Statement processed" })).toBeVisible();
    await expect(dialog.getByText("USD Cash Balance")).toBeVisible();
    await expect(dialog.getByText("Added 1 activity record.")).toBeVisible();
    await dialog.getByText("FX activity · 2026-01-31 (1)").click();
    await expect(dialog.getByRole("table", { name: "FX activity · 2026-01-31" }).getByText("GBP to USD conversion")).toBeVisible();
    await capture("uk-brokerage-pdf-complete");
    await auditDialog();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  });
}
