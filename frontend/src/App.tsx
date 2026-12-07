import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";

import { capturePortfolioSnapshot, getAccounts, getActivity, getBrokerConnectionStatuses, getCurrencies, getHoldings, getIncomeSummary, getPortfolioAllocation, getPortfolioReconciliation, getPortfolioSnapshots, getPortfolioSummary, getPortfolioValuation, getSettings, getTotalReturnAttribution, refreshFxRates, refreshPortfolioHistory, syncBroker } from "./api";
import { Onboarding, SettingsDialog } from "./CurrencySetup";
import { AiOnboarding } from "./AiSetup";
import { ImportDialog } from "./ImportDialog";
import { InsightsCard } from "./InsightsCard";
import { ActivityView, IncomeView, PortfolioView } from "./ReportingViews";
import { UpdateBanner } from "./UpdateBanner";
import { AboutDialog } from "./AboutDialog";
import { MarketDataDialog } from "./MarketDataDialog";
import { Overview } from "./Overview";

const navItems = [
  ["Overview", "⌁"],
  ["Portfolio", "◈"],
  ["Activity", "↗"],
] as const;

const moreItems = [
  ["Income", "◇"],
  ["Insights", "✦"],
] as const;

function BrandMark() {
  return (
    <div className="brand-mark" aria-hidden="true">
      <span />
      <span />
      <span />
    </div>
  );
}

function PortfolioLoading() {
  return (
    <section className="portfolio-loading" role="status" aria-live="polite" aria-label="Loading portfolio">
      <div className="portfolio-loading-mark"><BrandMark /><span className="portfolio-loading-ring" /></div>
      <span className="section-kicker">Preparing your portfolio</span>
      <h1>Bringing your figures together…</h1>
      <p>Worthweave is calculating holdings, prices and history securely on this Mac.</p>
      <div className="portfolio-loading-progress" aria-hidden="true"><span /></div>
      <small>Large account histories can take a little longer the first time. You can keep Worthweave open.</small>
    </section>
  );
}

export function App() {
  const queryClient = useQueryClient();
  const [activeView, setActiveView] = useState<(typeof navItems | typeof moreItems)[number][0]>("Overview");
  const [moreOpen, setMoreOpen] = useState(false);
  const [marketOpen, setMarketOpen] = useState(false);
  const moreButton = useRef<HTMLButtonElement>(null);
  const main = useRef<HTMLElement>(null);
  function closeMore() {
    if (moreOpen) moreButton.current?.focus();
    setMoreOpen(false);
  }
  function openView(view: typeof activeView) {
    setActiveView(view);
    closeMore();
    main.current?.scrollTo?.({ top: 0, behavior: "instant" });
    if (window.scrollY) window.scrollTo({ top: 0, behavior: "instant" });
  }
  const [importOpen, setImportOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  useEffect(() => {
    if (!isTauri()) return;
    const unlisten = listen("open-about-worthweave", () => setAboutOpen(true));
    return () => { void unlisten.then((dispose) => dispose()); };
  }, []);
  const settings = useQuery({
    queryKey: ["settings"],
    queryFn: ({ signal }) => getSettings(signal),
  });
  const currencies = useQuery({
    queryKey: ["currencies"],
    queryFn: ({ signal }) => getCurrencies(signal),
    staleTime: Infinity,
  });
  const ready = Boolean(settings.data?.onboarding_complete && settings.data?.ai_onboarding_complete);
  const summary = useQuery({
    queryKey: ["portfolio-summary"],
    queryFn: ({ signal }) => getPortfolioSummary(signal), enabled: ready,
  });
  const holdings = useQuery({ queryKey: ["holdings"], queryFn: ({ signal }) => getHoldings(signal), enabled: ready, staleTime: 5 * 60_000 });
  const accounts = useQuery({ queryKey: ["accounts"], queryFn: ({ signal }) => getAccounts(signal), enabled: ready, staleTime: 5 * 60_000 });
  const brokerConnections = useQuery({ queryKey: ["broker-connections"], queryFn: getBrokerConnectionStatuses, enabled: ready, refetchInterval: (query) => query.state.data?.some((status) => status.sync_state === "preparing") ? 65_000 : false });
  const brokerAttempts = useRef(new Map<string, number>());
  const brokerSync = useMutation({ mutationFn: syncBroker, onSuccess: async () => {
    await Promise.all([
      queryClient.invalidateQueries({ queryKey: ["broker-connections"] }),
      queryClient.invalidateQueries({ queryKey: ["portfolio-summary"] }),
      queryClient.invalidateQueries({ queryKey: ["holdings"] }),
      queryClient.invalidateQueries({ queryKey: ["valuation"] }),
      queryClient.invalidateQueries({ queryKey: ["allocation"] }),
      queryClient.invalidateQueries({ queryKey: ["total-return"] }),
      queryClient.invalidateQueries({ queryKey: ["reconciliation"] }),
    ]);
  } });
  useEffect(() => {
    if (!brokerConnections.data || brokerSync.isPending) return;
    const now = Date.now();
    const due = brokerConnections.data.find((status) => {
      if (!status.configured) return false;
      if (status.sync_state === "attention") return false;
      const attempted = brokerAttempts.current.get(status.account_id) ?? 0;
      if (now - attempted < 65_000) return false;
      if (status.sync_state === "preparing") return true;
      if (!status.last_success_at) return true;
      return now - new Date(status.last_success_at).getTime() >= 24 * 60 * 60_000;
    });
    if (due) {
      brokerAttempts.current.set(due.account_id, now);
      brokerSync.mutate(due.account_id);
    }
  }, [brokerConnections.data, brokerSync]);
  const activity = useQuery({ queryKey: ["activity"], queryFn: ({ signal }) => getActivity(signal), enabled: ready && activeView === "Activity" });
  const income = useQuery({ queryKey: ["income"], queryFn: ({ signal }) => getIncomeSummary(signal), enabled: ready && activeView === "Income" });
  const valuation = useQuery({ queryKey: ["valuation"], queryFn: ({ signal }) => getPortfolioValuation(signal), enabled: ready && (activeView === "Overview" || activeView === "Portfolio") });
  const autoSnapshot = useMutation({ mutationFn: capturePortfolioSnapshot, onSuccess: () => queryClient.invalidateQueries({ queryKey: ["performance"] }) });
  useEffect(() => {
    if (valuation.data?.valuation_complete && autoSnapshot.isIdle) autoSnapshot.mutate();
  }, [valuation.data?.valuation_complete, autoSnapshot]);
  const fxRefresh = useMutation({
    mutationFn: refreshFxRates,
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["valuation"] }),
        queryClient.invalidateQueries({ queryKey: ["allocation"] }),
        queryClient.invalidateQueries({ queryKey: ["total-return"] }),
      ]);
    },
  });
  useEffect(() => {
    if (ready && fxRefresh.isIdle) fxRefresh.mutate();
  }, [ready, fxRefresh]);
  const attribution = useQuery({ queryKey: ["total-return"], queryFn: ({ signal }) => getTotalReturnAttribution(signal), enabled: ready && activeView === "Portfolio" });
  const snapshots = useQuery({ queryKey: ["snapshots"], queryFn: ({ signal }) => getPortfolioSnapshots(signal), enabled: ready && activeView === "Portfolio" });
  const historyRefresh = useMutation({
    mutationFn: refreshPortfolioHistory,
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["performance"] }),
        queryClient.invalidateQueries({ queryKey: ["valuation"] }),
        queryClient.invalidateQueries({ queryKey: ["allocation"] }),
      ]);
    },
  });
  useEffect(() => {
    if (ready && historyRefresh.isIdle) historyRefresh.mutate();
  }, [ready, historyRefresh]);
  const allocation = useQuery({ queryKey: ["allocation"], queryFn: ({ signal }) => getPortfolioAllocation(signal), retry: false, enabled: ready && activeView === "Portfolio" });
  const reconciliation = useQuery({ queryKey: ["reconciliation"], queryFn: ({ signal }) => getPortfolioReconciliation(signal), enabled: ready && activeView === "Portfolio" });
  const portfolioIsPreparing = activeView === "Portfolio" && [
    accounts,
    holdings,
    valuation,
    attribution,
    allocation,
    reconciliation,
    snapshots,
  ].some((query) => query.isPending);
  const reportingCurrency = settings.data?.reporting_currency ?? "GBP";

  if (settings.isPending || currencies.isPending) {
    return <div className="startup-screen"><BrandMark /><span>Preparing your private portfolio…</span></div>;
  }
  if (settings.isError || currencies.isError) {
    return <div className="startup-screen error" role="alert"><strong>Worthweave couldn’t open its settings.</strong><span>{String(settings.error ?? currencies.error)}</span></div>;
  }
  if (!settings.data.onboarding_complete) {
    return <Onboarding currencies={currencies.data} />;
  }
  if (!settings.data.ai_onboarding_complete) return <AiOnboarding />;

  function navigationItem([label, icon]: (typeof navItems | typeof moreItems)[number]) {
    return (
      <button type="button" aria-current={activeView === label ? "page" : undefined} onClick={() => openView(label)} key={label}>
        <span aria-hidden="true">{icon}</span>{label}
      </button>
    );
  }

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <button className="brand" type="button" onClick={() => openView("Overview")} aria-label="Worthweave home">
          <BrandMark />
          <span>worthweave</span>
        </button>
        <nav aria-label="Primary navigation" onKeyDown={(event) => {
          if (event.key === "Escape") closeMore();
        }}>
          {navItems.map(navigationItem)}
          <button
            type="button"
            className="mobile-more"
            ref={moreButton}
            aria-expanded={moreOpen}
            aria-controls="more-destinations"
            data-current={moreItems.some(([label]) => label === activeView)}
            onClick={() => setMoreOpen(!moreOpen)}
          ><span aria-hidden="true">⋯</span>More</button>
          <div id="more-destinations" className="more-destinations" data-open={moreOpen}>
            {moreItems.map(navigationItem)}
            <button type="button" onClick={() => { closeMore(); setSettingsOpen(true); }}><span aria-hidden="true">⚙</span>Settings</button>
          </div>
        </nav>
      </aside>

      <main id="top" ref={main}>
        {activeView !== "Overview" && (
          <div className="page-actions">
            <button className="primary-button" type="button" onClick={() => setImportOpen(true)}><span aria-hidden="true">＋</span> Import data</button>
          </div>
        )}
        <UpdateBanner />

        {activeView === "Overview" && (
          <Overview
            summary={summary.data}
            valuation={valuation.data}
            error={summary.error ?? valuation.error}
            reportingCurrency={reportingCurrency}
            onImport={() => setImportOpen(true)}
            onUpdatePrices={() => setMarketOpen(true)}
            onOpenPortfolio={() => openView("Portfolio")}
          />
        )}
        {activeView === "Portfolio" && (portfolioIsPreparing ? <PortfolioLoading /> : (
          <PortfolioView
            accounts={accounts.data ?? []}
            holdings={holdings.data ?? []}
            reconciliation={reconciliation.data ?? []}
            valuation={valuation.data}
            attribution={attribution.data}
            allocation={allocation.data}
            snapshots={snapshots.data ?? []}
            reportingCurrency={reportingCurrency}
            onUpdateMarketData={() => setMarketOpen(true)}
          />
        ))}
        {activeView === "Activity" && <ActivityView events={activity.data ?? []} />}
        {activeView === "Income" && <IncomeView income={income.data ?? []} />}
        {activeView === "Insights" && (
          <section className="report-page insights-page">
            <header><span className="section-kicker">Private AI</span><h1>Ask about your portfolio</h1><p>Get clear answers based on the figures already shown in Worthweave.</p></header>
            <InsightsCard configured={Boolean(settings.data.ai_runtime && settings.data.ai_model && settings.data.ai_endpoint)} onOpenSettings={() => setSettingsOpen(true)} />
          </section>
        )}

        <footer className="app-privacy">Your data stays on this Mac</footer>
        <ImportDialog open={importOpen} onClose={() => setImportOpen(false)} />
        <MarketDataDialog open={marketOpen} onClose={() => setMarketOpen(false)} holdings={holdings.data ?? []} currencies={currencies.data} reportingCurrency={reportingCurrency} />
        <SettingsDialog accounts={accounts.data ?? []} currencies={currencies.data} currentCurrency={reportingCurrency} aiRuntime={settings.data.ai_runtime} aiModel={settings.data.ai_model} open={settingsOpen} onClose={() => setSettingsOpen(false)} />
        <AboutDialog open={aboutOpen} onClose={() => setAboutOpen(false)} />
      </main>
    </div>
  );
}
