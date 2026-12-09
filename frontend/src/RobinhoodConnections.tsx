import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { z } from "zod";
import type { Account } from "./api";

const choicesSchema = z.array(z.object({ id: z.string().uuid(), label: z.string() }));
const moneySchema = z.object({ currency: z.string(), amount: z.string().nullable() });
const statusSchema = z.object({
  connected: z.boolean(), as_of: z.string().nullable(),
  balances: z.object({ net_value: moneySchema.nullable(), cash: z.array(moneySchema) }).nullable(),
});
const activitySchema = z.object({ events_added: z.number().int().nonnegative() });

export function RobinhoodConnections({ accounts }: { accounts: Account[] }) {
  const robinhood = accounts.filter(({ broker }) => broker === "robinhood");
  if (!robinhood.length) return null;
  return (
    <section className="broker-settings robinhood-settings">
      <div>
        <h3>Robinhood positions</h3>
        <p>Connect Robinhood in your SnapTrade Personal dashboard as read-only. Worthweave stores the Personal API key in macOS Keychain.</p>
      </div>
      <div className="broker-connection-list">
        {robinhood.map((account) => account.jurisdiction === "GB" && account.account_type === "stocks_and_shares_isa"
          ? <article className="broker-connection" key={account.id}>
              <header><strong>{account.display_name}</strong></header>
              <p className="broker-fallback">SnapTrade does not support Robinhood UK ISAs.</p>
            </article>
          : <RobinhoodConnection key={account.id} account={account} />)}
      </div>
    </section>
  );
}

function RobinhoodConnection({ account }: { account: Account }) {
  const queryClient = useQueryClient();
  const accountId = account.id;
  const [clientId, setClientId] = useState("");
  const [consumerKey, setConsumerKey] = useState("");
  const [externalId, setExternalId] = useState("");
  const [feedback, setFeedback] = useState("");
  const credentials = { client_id: clientId.trim(), consumer_key: consumerKey.trim() };
  const status = useQuery({
    queryKey: ["robinhood-positions", accountId],
    queryFn: async () => statusSchema.parse(await invoke("robinhood_positions_status", { accountId })),
  });
  const discover = useMutation({
    mutationFn: async () => choicesSchema.parse(await invoke("discover_robinhood_accounts", { credentials })),
    onSuccess: () => setExternalId(""),
  });
  const sync = useMutation({
    mutationFn: async (mode: "connect" | "refresh" | "activity" | "disconnect") => {
      if (mode === "disconnect") return invoke("disconnect_robinhood_positions", { accountId });
      if (mode === "activity") return activitySchema.parse(await invoke("sync_robinhood_activity", { accountId }));
      return statusSchema.parse(await (mode === "connect"
        ? invoke("connect_robinhood_positions", { accountId, link: { credentials, external_id: externalId } })
        : invoke("refresh_robinhood_positions", { accountId })));
    },
    onMutate: () => setFeedback(""),
    onSuccess: async (result, mode) => {
      if (mode === "connect") {
        setClientId("");
        setConsumerKey("");
        setExternalId("");
        discover.reset();
      }
      if (mode === "activity") {
        const { events_added } = activitySchema.parse(result);
        setFeedback(events_added ? `${events_added} new activity records saved.` : "No new activity to sync.");
      }
      await Promise.all(["robinhood-positions", "portfolio-summary", "holdings", "valuation", "allocation", "performance", "total-return", "reconciliation", "activity", "income"].map((key) =>
        queryClient.invalidateQueries({ queryKey: [key] }),
      ));
    },
  });
  const problem = sync.error ?? discover.error ?? status.error;
  const busy = discover.isPending || sync.isPending;
  const balances = status.data?.balances;
  function formattedBalance(balance: z.infer<typeof moneySchema>) {
    return balance.amount === null ? "Unavailable" : new Intl.NumberFormat(undefined, { style: "currency", currency: balance.currency }).format(Number(balance.amount));
  }
  function clearDiscovery() {
    discover.reset();
    sync.reset();
    setExternalId("");
  }
  return <article className="broker-connection">
    <header><strong>{account.display_name}</strong></header>
    {status.data?.as_of && <p className="broker-fallback">Positions as of {new Date(status.data.as_of).toLocaleString()}</p>}
    {balances && (
      <dl className="robinhood-balances">
        {balances.net_value && <div><dt>Broker account value</dt><dd>{formattedBalance(balances.net_value)}</dd></div>}
        {balances.cash.map((balance) => <div key={balance.currency}><dt>Cash ({balance.currency})</dt><dd>{formattedBalance(balance)}</dd></div>)}
      </dl>
    )}
    {status.data?.connected ? (
      <div className="broker-connected">
        <div>
          <button className="secondary-button" type="button" disabled={busy} onClick={() => sync.mutate("refresh")}>{sync.isPending && sync.variables === "refresh" ? "Refreshing…" : "Refresh positions"}</button>
          <button className="secondary-button" type="button" disabled={busy} onClick={() => sync.mutate("activity")}>{sync.isPending && sync.variables === "activity" ? "Syncing activity…" : "Sync activity"}</button>
          <button className="secondary-button" type="button" disabled={busy} onClick={() => sync.mutate("disconnect")}>Disconnect</button>
        </div>
        <p>Choose SnapTrade activity or file import for transaction history in this account.</p>
      </div>
    ) : status.isSuccess && (
      <>
        <form onSubmit={(event) => { event.preventDefault(); discover.mutate(); }}>
          <label>SnapTrade client ID<input value={clientId} maxLength={256} onChange={(event) => { setClientId(event.target.value); clearDiscovery(); }} disabled={busy} required /></label>
          <label>SnapTrade consumer key<input type="password" autoComplete="off" value={consumerKey} maxLength={1024} onChange={(event) => { setConsumerKey(event.target.value); clearDiscovery(); }} disabled={busy} required /></label>
          <button className="secondary-button" type="submit" disabled={busy || !credentials.client_id || !credentials.consumer_key}>{discover.isPending ? "Looking for accounts…" : "Find Robinhood accounts"}</button>
        </form>
        {discover.data?.length === 0 && <p className="broker-fallback">No active read-only Robinhood accounts were found.</p>}
        {!!discover.data?.length && (
          <form onSubmit={(event) => { event.preventDefault(); sync.mutate("connect"); }}>
            <label>SnapTrade account<select value={externalId} onChange={(event) => setExternalId(event.target.value)} disabled={busy} required>
              <option value="" disabled>Select the matching account</option>
              {discover.data.map((option) => <option value={option.id} key={option.id}>{option.label}</option>)}
            </select></label>
            <button className="primary-button" type="submit" disabled={busy || !externalId}>{sync.isPending ? "Connecting…" : "Connect and sync positions"}</button>
          </form>
        )}
      </>
    )}
    {feedback && <p className="broker-fallback" role="status">{feedback}</p>}
    {problem && <small className="form-error" role="alert">{problem instanceof Error ? problem.message : String(problem)}</small>}
  </article>;
}
