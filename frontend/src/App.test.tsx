import "@testing-library/jest-dom/vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import { App } from "./App";
import { AiSettingsPanel } from "./AiSetup";

test("offers a consent-based repair and rechecks the existing private AI installation", async () => {
  let installed = false;
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "repair_private_ai") { installed = true; return; }
    if (command === "ai_recommendation") return {
      runtime: "rapid-mlx", runtime_name: "Rapid-MLX", model: "test-model",
      endpoint: "http://127.0.0.1:8000/v1", rationale: "Test", installed, supported: true,
    };
    throw new Error(String(command));
  });
  render(<QueryClientProvider client={new QueryClient()}><AiSettingsPanel runtime="rapid-mlx" model="original" /></QueryClientProvider>);
  const update = await screen.findByRole("button", { name: "Update private AI" });
  expect(installed).toBe(false);
  fireEvent.click(update);
  expect(await screen.findByText("Private AI passed its checks.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Update private AI" })).toBeNull();
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  isTauri: () => false,
}));

const currencies = [
  { code: "GBP", name: "British pound", symbol: "£" },
  { code: "EUR", name: "Euro", symbol: "€" },
];

function mockNativeCommands(onboardingComplete: boolean, aiOnboardingComplete = true) {
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (["list_accounts", "list_holdings", "list_activity", "income_summary", "list_portfolio_snapshots", "portfolio_reconciliation", "broker_connection_statuses"].includes(command)) return [];
    if (command === "list_currencies") return currencies;
    if (command === "create_account") {
      const input = (args as { input: { broker: string; jurisdiction: "GB" | "US"; account_type: string; display_name: string } }).input;
      return { id: crypto.randomUUID(), base_currency: input.jurisdiction === "US" ? "USD" : "GBP", ...input };
    }
    if (command === "get_settings") return {
      reporting_currency: onboardingComplete ? "GBP" : null,
      onboarding_complete: onboardingComplete,
      ai_onboarding_complete: aiOnboardingComplete,
      ai_runtime: null, ai_model: null, ai_endpoint: null,
    };
    if (command === "portfolio_valuation") return {
      reporting_currency: "GBP", total_value: null, missing_price_count: 0,
      valuation_complete: false, valued_holding_count: 0,
      missing_fx_count: 0, stale_price_count: 0, stale_fx_count: 0,
      total_gain_loss: null, holdings: [],
    };
    if (command === "portfolio_total_return") return {
      reporting_currency: "GBP", coverage_start: null, coverage_end: null, status: "unavailable",
      realized_gain_loss: null, unrealized_gain_loss: null, dividends: null, interest: null,
      fees: null, taxes: null, fx_impact: null, attributed_subtotal: null, total_return: null,
      notes: ["Import your account history to calculate your investment return."],
    };
    if (command === "portfolio_allocation") return { reporting_currency: "GBP", by_account: [], by_currency: [], by_platform: [], by_asset_class: [], by_sector: [], by_geography: [] };
    if (command === "update_settings") return {
      reporting_currency: "GBP",
      onboarding_complete: true,
      ai_onboarding_complete: false,
      ai_runtime: null, ai_model: null, ai_endpoint: null,
    };
    return {
      reporting_currency: "GBP",
      account_count: 0,
      import_count: 0,
      data_status: "awaiting_imports",
    };
  });
}

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

test("renders truthful empty portfolio state", async () => {
  mockNativeCommands(true);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });

  render(
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>,
  );

  expect(await screen.findByRole("heading", { name: "Overview" })).toBeInTheDocument();
  expect(await screen.findByText("No holdings to value yet")).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Add your first account" })).toBeInTheDocument();
  expect(screen.queryByLabelText("Your question")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Insights" }));
  expect(screen.getByRole("button", { name: /set up private ai in settings/i })).toBeEnabled();
  expect(vi.mocked(invoke).mock.calls.some(([command]) => command === "list_holdings")).toBe(true);
  expect(vi.mocked(invoke).mock.calls.some(([command]) => command === "list_accounts")).toBe(true);

  fireEvent.click(screen.getByRole("button", { name: "Portfolio" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("list_holdings"));
  expect(await screen.findByRole("heading", { name: /what changed your return/i })).toBeInTheDocument();
  expect(screen.getByText(/import your account history to calculate your investment return/i)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Overview" }));

  fireEvent.click(screen.getByRole("button", { name: /import data/i }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("list_accounts"));
  expect(screen.getByRole("heading", { name: /import account history/i })).toBeInTheDocument();
  expect(screen.getByText(/never need to share your broker password/i)).toBeInTheDocument();
});

test("shows branded progress while core portfolio data is still loading", async () => {
  mockNativeCommands(true);
  const nativeImplementation = vi.mocked(invoke).getMockImplementation();
  let finishAttribution: ((value: unknown) => void) | undefined;
  vi.mocked(invoke).mockImplementation((command, args) => {
    if (command === "portfolio_total_return") return new Promise((resolve) => { finishAttribution = resolve; });
    return nativeImplementation!(command, args);
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><App /></QueryClientProvider>);

  expect(await screen.findByRole("heading", { name: "Overview" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Portfolio" }));
  expect(screen.getByRole("status", { name: "Loading portfolio" })).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: /bringing your figures together/i })).toBeInTheDocument();

  finishAttribution?.({
    reporting_currency: "GBP", coverage_start: null, coverage_end: null, status: "unavailable",
    realized_gain_loss: null, unrealized_gain_loss: null, dividends: null, interest: null,
    fees: null, taxes: null, fx_impact: null, attributed_subtotal: null, total_return: null,
    notes: ["Import your account history to calculate your investment return."],
  });
  expect(await screen.findByRole("heading", { name: /your investments/i })).toBeInTheDocument();
});

test("offers a read-only Trading 212 connection per local account", async () => {
  mockNativeCommands(true);
  const nativeImplementation = vi.mocked(invoke).getMockImplementation();
  const accountId = crypto.randomUUID();
  vi.mocked(invoke).mockImplementation((command, args) => {
    if (command === "list_accounts") return Promise.resolve([{ id: accountId, broker: "trading_212", jurisdiction: "GB", account_type: "stocks_and_shares_isa", display_name: "Trading 212 ISA", base_currency: "GBP" }]);
    if (command === "broker_connection_statuses") return Promise.resolve([{ account_id: accountId, provider: "trading_212", configured: false, environment: "live", external_account_id: null, last_success_at: null, last_error: null, retry_after_at: null, sync_state: "disconnected" }]);
    return nativeImplementation!(command, args);
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><App /></QueryClientProvider>);

  expect(await screen.findByRole("heading", { name: "Overview" })).toBeInTheDocument();
  fireEvent.click(screen.getAllByRole("button", { name: /settings/i })[0]!);
  expect(await screen.findByRole("heading", { name: "Settings" })).toBeInTheDocument();
  expect(screen.getAllByText("Trading 212 ISA").length).toBeGreaterThan(0);
  expect(screen.getByRole("button", { name: /connect account/i })).toBeEnabled();
  expect(screen.getByText(/saves them securely on this Mac/i)).toBeInTheDocument();
  expect(screen.getByText(/never receives trading permission/i)).toBeInTheDocument();
});

test("offers an IBKR Flex connection per local IBKR account", async () => {
  mockNativeCommands(true);
  const nativeImplementation = vi.mocked(invoke).getMockImplementation();
  const accountId = crypto.randomUUID();
  vi.mocked(invoke).mockImplementation((command, args) => {
    if (command === "list_accounts") return Promise.resolve([{ id: accountId, broker: "ibkr", jurisdiction: "GB", account_type: "invest", display_name: "IBKR Invest", base_currency: "GBP" }]);
    if (command === "broker_connection_statuses") return Promise.resolve([{ account_id: accountId, provider: "ibkr", configured: false, environment: "live", external_account_id: null, last_success_at: null, last_error: null, retry_after_at: null, sync_state: "disconnected" }]);
    return nativeImplementation!(command, args);
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><App /></QueryClientProvider>);

  expect(await screen.findByRole("heading", { name: "Overview" })).toBeInTheDocument();
  fireEvent.click(screen.getAllByRole("button", { name: /settings/i })[0]!);
  expect(await screen.findByLabelText("Flex token")).toBeInTheDocument();
  expect(screen.getByLabelText("Activity Query ID")).toHaveAttribute("inputmode", "numeric");
  expect(screen.getByRole("button", { name: /connect account/i })).toBeEnabled();
  expect(screen.getByText(/setup guide explains each step/i)).toBeInTheDocument();
});

test("presents private AI markdown as a structured results dialog", async () => {
  mockNativeCommands(true);
  const nativeImplementation = vi.mocked(invoke).getMockImplementation();
  vi.mocked(invoke).mockImplementation((command, args) => {
    if (command === "get_settings") return Promise.resolve({
      reporting_currency: "GBP", onboarding_complete: true, ai_onboarding_complete: true,
      ai_runtime: "rapid-mlx", ai_model: "qwen3.5-4b-4bit", ai_endpoint: "http://127.0.0.1:8000/v1",
    });
    if (command === "explain_portfolio") return Promise.resolve({
      answer: "## Portfolio balance\nYour holdings are spread across two accounts.\n\n### Largest positions\n- **Example plc (EXM):** £120.00\n- **Sample Inc (SMP):** £80.00",
      model: "qwen3.5-4b-4bit", generated_at: new Date().toISOString(),
    });
    return nativeImplementation!(command, args);
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><App /></QueryClientProvider>);

  expect(await screen.findByRole("heading", { name: "Overview" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Insights" }));
  fireEvent.click(await screen.findByRole("button", { name: /ask worthweave/i }));

  expect(await screen.findByRole("dialog")).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Portfolio balance" })).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Largest positions" })).toBeInTheDocument();
  expect(screen.getByText("Example plc (EXM):")).toBeInTheDocument();
  expect(screen.queryByText(/\*\*/)).not.toBeInTheDocument();
});

test("requires a main currency during first-run onboarding", async () => {
  mockNativeCommands(false);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });

  render(
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>,
  );

  expect(await screen.findByRole("heading", { name: /bring your portfolio/i })).toBeInTheDocument();
  expect(screen.getByRole("checkbox", { name: /trading 212 stocks and shares isa/i })).toBeChecked();
  expect(screen.getByRole("checkbox", { name: /trading 212 invest/i })).not.toBeChecked();
  expect(screen.getByLabelText("Robinhood account region")).toHaveValue("GB");
  expect(screen.getByRole("checkbox", { name: /robinhood gb individual brokerage/i })).not.toBeChecked();
  fireEvent.change(screen.getByLabelText("Robinhood account region"), { target: { value: "US" } });
  expect(screen.getByRole("checkbox", { name: /robinhood us roth ira/i })).not.toBeChecked();
  expect(vi.mocked(invoke).mock.calls.some(([command]) => command === "portfolio_summary")).toBe(false);
  const currencySelect = screen.getByLabelText("Main currency");
  fireEvent.change(currencySelect, { target: { value: "EUR" } });
  expect(currencySelect).toHaveValue("EUR");
  fireEvent.click(screen.getByRole("button", { name: /continue/i }));

  await waitFor(() => expect(invoke).toHaveBeenCalledWith("update_settings", {
    input: { reporting_currency: "EUR" },
  }));
  expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === "create_account")).toHaveLength(3);
});

test("offers explicit device-tuned local AI setup or skip", async () => {
  mockNativeCommands(true, false);
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "get_settings") return { reporting_currency: "GBP", onboarding_complete: true, ai_onboarding_complete: false, ai_runtime: null, ai_model: null, ai_endpoint: null };
    if (command === "list_currencies") return currencies;
    if (command === "ai_recommendation") return { runtime: "rapid-mlx", runtime_name: "Rapid-MLX", model: "gpt-oss-20b-mxfp4-q8", endpoint: "http://127.0.0.1:8000/v1", rationale: "Apple Silicon with 24 GB unified memory.", installed: false, supported: true };
    return [];
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><App /></QueryClientProvider>);
  expect(await screen.findByRole("heading", { name: /clear answers/i })).toBeInTheDocument();
  expect(await screen.findByText("Chosen for this Mac")).toBeInTheDocument();
  const technicalDetails = screen.getByText("Technical details").closest("details");
  expect(technicalDetails).not.toBeNull();
  fireEvent.click(screen.getByText("Technical details"));
  expect(technicalDetails).toHaveTextContent("gpt-oss-20b-mxfp4-q8");
  expect(screen.getByRole("button", { name: /^set up private ai/i })).toBeEnabled();
  fireEvent.click(screen.getByRole("button", { name: /continue without ai/i }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("skip_ai_setup"));
});
