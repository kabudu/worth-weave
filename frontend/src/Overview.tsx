import type { PortfolioSummary, ValuationSummary } from "./api";
import { gainLossTone } from "./gainLoss";
import { valuationIssues } from "./valuationIssues";

type Props = {
  summary?: PortfolioSummary;
  valuation?: ValuationSummary;
  error: Error | null;
  reportingCurrency: string;
  onImport: () => void;
  onUpdatePrices: () => void;
  onOpenPortfolio: () => void;
};

export function Overview({ summary, valuation, error, reportingCurrency, onImport, onUpdatePrices, onOpenPortfolio }: Props) {
  const totalHoldings = valuation?.holdings.length ?? 0;
  const totalValue = valuation?.total_value ?? null;
  const gainLoss = totalValue === null ? null : valuation?.total_gain_loss ?? null;
  const accountCount = summary?.account_count ?? 0;
  const importCount = summary?.import_count ?? 0;
  const currency = new Intl.NumberFormat(undefined, { style: "currency", currency: reportingCurrency });
  const signedCurrency = new Intl.NumberFormat(undefined, { style: "currency", currency: reportingCurrency, signDisplay: "exceptZero" });
  const priceIssues = valuationIssues(valuation);
  const needsSetup = summary && valuation && !error && totalHoldings === 0 && importCount === 0;
  const setupSteps = [
    [accountCount > 0, "Create an account"],
    [importCount > 0, "Import broker history"],
    [totalHoldings > 0, "Review your holdings"],
  ] as const;

  return (
    <section className="overview" aria-labelledby="overview-title">
      <header className="overview-header">
        <h1 id="overview-title">Overview</h1>
        <button className="primary-button" type="button" onClick={onImport}><span aria-hidden="true">＋</span> Import data</button>
      </header>

      <div className="overview-value" aria-labelledby="overview-value-title">
        <h2 id="overview-value-title">{totalHoldings > 0 && !valuation?.valuation_complete ? "Valued so far" : "Portfolio value"}</h2>
        <p className="overview-amount">{totalValue === null ? "\u2014" : currency.format(Number(totalValue))}</p>
        {gainLoss !== null && <p className="overview-gain"><strong className={`gain-loss ${gainLossTone(gainLoss)}`}>{signedCurrency.format(Number(gainLoss))}</strong> Total gain / loss</p>}
        {!error && (
          <p className="overview-status" role="status">
            {!valuation ? "Calculating portfolio value…" : totalHoldings > 0 ? `${valuation.valued_holding_count} of ${totalHoldings} holdings valued` : "No holdings to value yet"}
          </p>
        )}
        {priceIssues.length > 0 && (
          <div className="overview-attention">
            <p>{priceIssues.join(" · ")}</p>
            <button type="button" className="secondary-button" onClick={onUpdatePrices}>Update prices</button>
          </div>
        )}
      </div>

      {error && (
        <div className="service-alert" role="alert">
          <div><strong>Portfolio data is unavailable</strong><p>{error.message}</p></div>
        </div>
      )}

      {summary && (
        <div className="overview-account-line">
          <p>{accountCount} {accountCount === 1 ? "account" : "accounts"} · {importCount} {importCount === 1 ? "file" : "files"} imported</p>
          {totalHoldings > 0 && <button type="button" className="overview-link" onClick={onOpenPortfolio}>View portfolio <span aria-hidden="true">→</span></button>}
        </div>
      )}

      {needsSetup && (
        <div className="overview-setup">
          <div className="overview-setup-step">
            <div><h2>{accountCount === 0 ? "Add your first account" : "Import your broker history"}</h2>
              <p>{accountCount === 0 ? "Create a local account for each broker account you want to track." : "Add a broker file to see your holdings here."}</p>
            </div>
            {accountCount === 0 && <button type="button" className="secondary-button" onClick={onImport}>Add account</button>}
          </div>
          <details>
            <summary>Setup checklist</summary>
            <ol>{setupSteps.map(([complete, label]) => (
              <li key={label}>{label}{complete && <span> · Done</span>}</li>
            ))}</ol>
          </details>
        </div>
      )}
    </section>
  );
}
