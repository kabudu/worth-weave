import type { ValuationSummary } from "./api";

export function valuationCoverage(valuation: ValuationSummary) {
  const total = valuation.holdings.length;
  return `${valuation.valued_holding_count} of ${total} ${total === 1 ? "holding" : "holdings"} valued`;
}

export function valuationIssues(valuation?: ValuationSummary) {
  if (!valuation) return [];
  const problems = [
    [valuation.missing_price_count, "price", "prices", "missing"],
    [valuation.missing_fx_count, "exchange rate", "exchange rates", "missing"],
    [valuation.stale_price_count, "price", "prices", "stale"],
    [valuation.stale_fx_count, "exchange rate", "exchange rates", "stale"],
  ] as const;
  return problems.filter(([count]) => count > 0).map(([count, singular, plural, problem]) => {
    const label = count === 1 ? singular : plural;
    return problem === "missing" ? `${count} ${label} missing` : `${count} stale ${label}`;
  });
}
