import { z } from "zod";
import { invoke } from "@tauri-apps/api/core";

const portfolioSummarySchema = z.object({
  reporting_currency: z.string().regex(/^[A-Z]{3}$/),
  account_count: z.number().int().nonnegative(),
  import_count: z.number().int().nonnegative(),
  data_status: z.enum(["awaiting_imports", "partial", "current"]),
});

export type PortfolioSummary = z.infer<typeof portfolioSummarySchema>;

const accountSchema = z.object({
  id: z.string().uuid(),
  broker: z.enum(["trading_212", "ibkr", "robinhood"]),
  jurisdiction: z.enum(["GB", "US"]),
  account_type: z.enum(["invest", "individual_brokerage", "stocks_and_shares_isa", "joint_jtwros", "traditional_ira", "roth_ira", "custodial_utma"]),
  display_name: z.string(),
  base_currency: z.string().regex(/^[A-Z]{3}$/),
});

const importResultSchema = z.object({
  batch_id: z.string().uuid(),
  coverage_start: z.string(),
  coverage_end: z.string(),
  events_added: z.number().int().nonnegative(),
  warnings: z.array(z.string()),
  statement: z.object({
    positions: z.number().int().nonnegative(),
    closing_cash: z.array(z.object({ label: z.string(), currency: z.enum(["GBP", "USD"]), amount: z.string() })),
    reported_tables: z.array(z.object({
      title: z.string(), columns: z.array(z.string()), rows: z.array(z.array(z.string())), totals: z.array(z.string()),
    })).optional(),
  }).optional(),
});

export type Account = z.infer<typeof accountSchema>;
export type Broker = Account["broker"];
export type AccountType = Account["account_type"];
export type ImportResult = z.infer<typeof importResultSchema>;

const brokerConnectionStatusSchema = z.object({
  account_id: z.string().uuid(), provider: z.enum(["trading_212", "ibkr"]),
  configured: z.boolean(), environment: z.enum(["live", "demo"]),
  external_account_id: z.string().nullable(), last_success_at: z.string().nullable(),
  last_error: z.string().nullable(), retry_after_at: z.string().nullable(),
  sync_state: z.enum(["disconnected", "ready", "preparing", "current", "attention"]),
});
const brokerSyncResultSchema = z.object({
  account_id: z.string().uuid(), state: z.enum(["preparing", "complete"]),
  events_added: z.number().int().nonnegative(), positions_updated: z.number().int().nonnegative(),
  coverage_start: z.string().nullable(), coverage_end: z.string().nullable(), message: z.string(),
});
export type BrokerConnectionStatus = z.infer<typeof brokerConnectionStatusSchema>;
export type BrokerSyncResult = z.infer<typeof brokerSyncResultSchema>;

const appSettingsSchema = z.object({
  reporting_currency: z.string().regex(/^[A-Z]{3}$/).nullable(),
  onboarding_complete: z.boolean(),
  ai_onboarding_complete: z.boolean(),
  ai_runtime: z.string().nullable(),
  ai_model: z.string().nullable(),
  ai_endpoint: z.string().url().nullable(),
});

const aiRecommendationSchema = z.object({
  runtime: z.enum(["rapid-mlx", "ollama"]),
  runtime_name: z.string().min(1),
  model: z.string().min(1),
  endpoint: z.string().url(),
  rationale: z.string().min(1),
  installed: z.boolean(),
  supported: z.boolean(),
});

const currencyOptionSchema = z.object({
  code: z.string().regex(/^[A-Z]{3}$/),
  name: z.string().min(1),
  symbol: z.string().min(1),
});

export type AppSettings = z.infer<typeof appSettingsSchema>;
export type CurrencyOption = z.infer<typeof currencyOptionSchema>;
export type AiRecommendation = z.infer<typeof aiRecommendationSchema>;

const exactString = z.string().regex(/^-?\d+(?:\.\d+)?$/);
const activityEventSchema = z.object({
  id: z.string().uuid(), account_id: z.string().uuid(), account_name: z.string(),
  broker: z.enum(["trading_212", "ibkr", "robinhood"]), event_type: z.string(), occurred_at: z.string(),
  description: z.string(), amount: exactString.nullable(), currency: z.string().nullable(),
  quantity: exactString.nullable(), instrument_id: z.string().nullable(),
  symbol: z.string().nullable(), instrument_name: z.string().nullable(),
});
const holdingSchema = z.object({
  account_id: z.string().uuid(), account_name: z.string(), broker: z.enum(["trading_212", "ibkr", "robinhood"]),
  instrument_id: z.string(), symbol: z.string().nullable(), name: z.string().nullable(),
  asset_class: z.string().nullable(), sector: z.string().nullable(), geography: z.string().nullable(),
  quantity: exactString, cost_basis: exactString.nullable(),
  average_cost: exactString.nullable(), currency: z.string().nullable(), cost_basis_complete: z.boolean(),
});
const incomeSummarySchema = z.object({
  currency: z.string(), dividends: exactString, interest: exactString, total: exactString,
});
const priceQuoteSchema = z.object({
  instrument_id: z.string(), price: exactString, currency: z.string(), as_of: z.string(), source: z.string(), stale: z.boolean(),
});
const valuationSummarySchema = z.object({
  reporting_currency: z.string(), total_value: exactString.nullable(),
  valuation_complete: z.boolean(), valued_holding_count: z.number().int().nonnegative(),
  missing_price_count: z.number().int().nonnegative(), missing_fx_count: z.number().int().nonnegative(),
  stale_price_count: z.number().int().nonnegative(), stale_fx_count: z.number().int().nonnegative(),
  total_gain_loss: exactString.nullable(),
  holdings: z.array(z.object({
    holding: holdingSchema, price: priceQuoteSchema.nullable(), market_value: exactString.nullable(),
    reporting_value: exactString.nullable(), reporting_currency: z.string(),
    reporting_cost_basis: exactString.nullable(), gain_loss: exactString.nullable(),
  })),
});
const totalReturnAttributionSchema = z.object({
  reporting_currency: z.string().regex(/^[A-Z]{3}$/),
  coverage_start: z.string().nullable(), coverage_end: z.string().nullable(),
  status: z.enum(["complete", "partial", "unavailable"]),
  realized_gain_loss: exactString.nullable(), unrealized_gain_loss: exactString.nullable(),
  dividends: exactString.nullable(), interest: exactString.nullable(), fees: exactString.nullable(),
  taxes: exactString.nullable(), fx_impact: exactString.nullable(), attributed_subtotal: exactString.nullable(),
  total_return: exactString.nullable(), notes: z.array(z.string()),
});
const portfolioSnapshotSchema = z.object({
  id: z.string().uuid(), captured_at: z.string(), reporting_currency: z.string(), total_value: exactString,
});
const performanceHistorySchema = z.object({
  reporting_currency: z.string(), scope: z.string(), coverage: z.enum(["broker_imports", "market_reconstructed", "partial"]),
  points: z.array(z.object({ date: z.string(), value: exactString })),
});
const allocationReportSchema = z.object({
  reporting_currency: z.string(),
  by_account: z.array(z.object({ label: z.string(), value: exactString, percentage: exactString })),
  by_currency: z.array(z.object({ label: z.string(), value: exactString, percentage: exactString })),
  by_platform: z.array(z.object({ label: z.string(), value: exactString, percentage: exactString })),
  by_asset_class: z.array(z.object({ label: z.string(), value: exactString, percentage: exactString })),
  by_sector: z.array(z.object({ label: z.string(), value: exactString, percentage: exactString })),
  by_geography: z.array(z.object({ label: z.string(), value: exactString, percentage: exactString })),
});
const reconciliationItemSchema = z.object({
  account_id: z.string().uuid(), account_name: z.string(), instrument_id: z.string(),
  as_of: z.string().nullable(), ledger_quantity: exactString,
  broker_quantity: exactString.nullable(), difference: exactString.nullable(),
  status: z.enum(["matched", "broker_basis", "mismatch", "unavailable"]),
});

export type ActivityEvent = z.infer<typeof activityEventSchema>;
export type Holding = z.infer<typeof holdingSchema>;
export type IncomeSummary = z.infer<typeof incomeSummarySchema>;
export type ValuationSummary = z.infer<typeof valuationSummarySchema>;
export type TotalReturnAttribution = z.infer<typeof totalReturnAttributionSchema>;
export type PortfolioSnapshot = z.infer<typeof portfolioSnapshotSchema>;
export type PerformanceHistory = z.infer<typeof performanceHistorySchema>;
export type AllocationReport = z.infer<typeof allocationReportSchema>;
export type ReconciliationItem = z.infer<typeof reconciliationItemSchema>;
const portfolioExplanationSchema = z.object({ answer: z.string().min(1), model: z.string(), generated_at: z.string() });
export type PortfolioExplanation = z.infer<typeof portfolioExplanationSchema>;

export async function getPortfolioSummary(signal?: AbortSignal): Promise<PortfolioSummary> {
  signal?.throwIfAborted();
  return portfolioSummarySchema.parse(await invoke("portfolio_summary"));
}

export async function getAccounts(signal?: AbortSignal): Promise<Account[]> {
  signal?.throwIfAborted();
  return z.array(accountSchema).parse(await invoke("list_accounts"));
}

export async function getSettings(signal?: AbortSignal): Promise<AppSettings> {
  signal?.throwIfAborted();
  return appSettingsSchema.parse(await invoke("get_settings"));
}

export async function getCurrencies(signal?: AbortSignal): Promise<CurrencyOption[]> {
  signal?.throwIfAborted();
  return z.array(currencyOptionSchema).parse(await invoke("list_currencies"));
}

export async function updateSettings(reportingCurrency: string): Promise<AppSettings> {
  return appSettingsSchema.parse(await invoke("update_settings", {
    input: { reporting_currency: reportingCurrency },
  }));
}

export type InitialAccount = Pick<Account, "broker" | "jurisdiction" | "account_type" | "display_name">;

export async function completeInitialSetup(reportingCurrency: string, requestedAccounts: InitialAccount[]): Promise<AppSettings> {
  const existing = await getAccounts();
  for (const account of requestedAccounts) {
    const alreadyExists = existing.some((candidate) =>
      candidate.broker === account.broker && candidate.jurisdiction === account.jurisdiction && candidate.account_type === account.account_type,
    );
    if (!alreadyExists) await createAccount({
      broker: account.broker,
      jurisdiction: account.jurisdiction,
      account_type: account.account_type,
      display_name: account.display_name,
    });
  }
  return updateSettings(reportingCurrency);
}

export async function getAiRecommendation(signal?: AbortSignal): Promise<AiRecommendation> {
  signal?.throwIfAborted();
  return aiRecommendationSchema.parse(await invoke("ai_recommendation"));
}

export async function repairPrivateAi(): Promise<void> {
  await invoke("repair_private_ai");
}

export async function setupRecommendedAi(): Promise<AppSettings> {
  return appSettingsSchema.parse(await invoke("setup_recommended_ai"));
}

export async function skipAiSetup(): Promise<AppSettings> {
  return appSettingsSchema.parse(await invoke("skip_ai_setup"));
}

export async function explainPortfolio(question: string): Promise<PortfolioExplanation> {
  return portfolioExplanationSchema.parse(await invoke("explain_portfolio", { input: { question } }));
}

export async function getActivity(signal?: AbortSignal): Promise<ActivityEvent[]> {
  signal?.throwIfAborted();
  return z.array(activityEventSchema).parse(await invoke("list_activity", { limit: 250 }));
}

export async function getHoldings(signal?: AbortSignal): Promise<Holding[]> {
  signal?.throwIfAborted();
  return z.array(holdingSchema).parse(await invoke("list_holdings"));
}

export async function getIncomeSummary(signal?: AbortSignal): Promise<IncomeSummary[]> {
  signal?.throwIfAborted();
  return z.array(incomeSummarySchema).parse(await invoke("income_summary"));
}

export async function getPortfolioValuation(signal?: AbortSignal): Promise<ValuationSummary> {
  signal?.throwIfAborted();
  return valuationSummarySchema.parse(await invoke("portfolio_valuation"));
}

export async function getTotalReturnAttribution(signal?: AbortSignal): Promise<TotalReturnAttribution> {
  signal?.throwIfAborted();
  return totalReturnAttributionSchema.parse(await invoke("portfolio_total_return"));
}

export async function setMarketPrice(input: { instrument_id: string; price: string; currency: string }) {
  return priceQuoteSchema.parse(await invoke("set_market_price", { input }));
}

export async function setFxRate(input: { base_currency: string; quote_currency: string; rate: string }) {
  return invoke("set_fx_rate", { input });
}

const fxRefreshResultSchema = z.object({
  as_of: z.string(), rates_saved: z.number().int().nonnegative(), source: z.string(),
});

export async function refreshFxRates() {
  return fxRefreshResultSchema.parse(await invoke("refresh_fx_rates"));
}

const massiveProviderStatusSchema = z.object({ configured: z.boolean() });
const massiveRefreshResultSchema = z.object({
  requested: z.number().int().nonnegative(), prices_saved: z.number().int().nonnegative(),
  delisted: z.array(z.string()), foreign_inactive_matches: z.array(z.string()), not_found: z.array(z.string()), unsupported: z.array(z.string()),
  failed: z.array(z.string()),
});
export type MassiveRefreshResult = z.infer<typeof massiveRefreshResultSchema>;
export async function getMassiveProviderStatus() {
  return massiveProviderStatusSchema.parse(await invoke("massive_provider_status"));
}
export async function saveMassiveApiKey(apiKey: string) {
  return massiveProviderStatusSchema.parse(await invoke("save_massive_api_key", { input: { api_key: apiKey } }));
}
export async function removeMassiveApiKey() {
  return massiveProviderStatusSchema.parse(await invoke("remove_massive_api_key"));
}
export async function refreshMassivePrices() {
  return massiveRefreshResultSchema.parse(await invoke("refresh_massive_prices"));
}

export async function updateInstrumentMetadata(input: { instrument_id: string; asset_class: string; sector: string; geography: string }) {
  await invoke("update_instrument_metadata", { input });
}

export async function getPortfolioSnapshots(signal?: AbortSignal): Promise<PortfolioSnapshot[]> {
  signal?.throwIfAborted();
  return z.array(portfolioSnapshotSchema).parse(await invoke("list_portfolio_snapshots"));
}

export async function getPortfolioPerformance(scope: string, signal?: AbortSignal): Promise<PerformanceHistory> {
  signal?.throwIfAborted();
  return performanceHistorySchema.parse(await invoke("portfolio_performance_history", { scope }));
}

const historyRefreshSchema = z.object({ requested: z.number().int().nonnegative(), updated: z.number().int().nonnegative(), unavailable: z.number().int().nonnegative(), source: z.string() });
export async function refreshPortfolioHistory() {
  return historyRefreshSchema.parse(await invoke("refresh_portfolio_history"));
}

export async function capturePortfolioSnapshot(): Promise<PortfolioSnapshot> {
  return portfolioSnapshotSchema.parse(await invoke("capture_portfolio_snapshot"));
}

export async function getPortfolioAllocation(signal?: AbortSignal): Promise<AllocationReport> {
  signal?.throwIfAborted();
  return allocationReportSchema.parse(await invoke("portfolio_allocation"));
}

export async function getPortfolioReconciliation(signal?: AbortSignal): Promise<ReconciliationItem[]> {
  signal?.throwIfAborted();
  return z.array(reconciliationItemSchema).parse(await invoke("portfolio_reconciliation"));
}

export async function createEncryptedBackup(path: string, password: string): Promise<void> {
  await invoke("create_encrypted_backup", { input: { path, password } });
}

export async function restoreEncryptedBackup(path: string, password: string): Promise<void> {
  await invoke("restore_encrypted_backup", { input: { path, password } });
}

export async function exportPortfolioJson(path: string): Promise<void> {
  await invoke("export_portfolio_json", { path });
}

export async function createAccount(input: {
  broker: Broker;
  jurisdiction: Account["jurisdiction"];
  account_type: AccountType;
  display_name: string;
}): Promise<Account> {
  return accountSchema.parse(await invoke("create_account", { input }));
}

export async function importBrokerFile(account: Account, filePath: string): Promise<ImportResult> {
  return importResultSchema.parse(await invoke("import_broker_file", {
    accountId: account.id,
    filePath,
    confirmedAccountType: account.account_type,
  }));
}

export async function getBrokerConnectionStatuses(): Promise<BrokerConnectionStatus[]> {
  return z.array(brokerConnectionStatusSchema).parse(await invoke("broker_connection_statuses"));
}

export async function connectTrading212(input: { account_id: string; api_key: string; api_secret: string; environment: "live" | "demo" }): Promise<BrokerConnectionStatus> {
  return brokerConnectionStatusSchema.parse(await invoke("connect_trading212", { input }));
}

export async function connectIbkrFlex(input: { account_id: string; token: string; query_id: string }): Promise<BrokerConnectionStatus> {
  return brokerConnectionStatusSchema.parse(await invoke("connect_ibkr_flex", { input }));
}

export async function disconnectBroker(accountId: string): Promise<void> {
  await invoke("disconnect_broker", { input: { account_id: accountId } });
}

export async function syncBroker(accountId: string): Promise<BrokerSyncResult> {
  return brokerSyncResultSchema.parse(await invoke("sync_broker", { input: { account_id: accountId } }));
}
