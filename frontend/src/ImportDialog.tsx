import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState } from "react";
import type { FormEvent } from "react";

import {
  createAccount,
  getAccounts,
  importBrokerFile,
  type Account,
  type AccountType,
  type Broker,
  type ImportResult,
} from "./api";

type ImportDialogProps = {
  open: boolean;
  onClose: () => void;
};

type ImportSummary = ImportResult & { reportedStatements: ImportResult[] };

function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

function fileName(path: string) {
  return path.split(/[\\/]/).at(-1) ?? path;
}

export function ImportDialog({ open, onClose }: ImportDialogProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const importFormRef = useRef<HTMLFormElement>(null);
  const feedbackRef = useRef<HTMLElement>(null);
  const queryClient = useQueryClient();
  const accounts = useQuery({ queryKey: ["accounts"], queryFn: ({ signal }) => getAccounts(signal), enabled: open });
  const [selectedId, setSelectedId] = useState("");
  const [broker, setBroker] = useState<Broker>("trading_212");
  const [jurisdiction, setJurisdiction] = useState<Account["jurisdiction"]>("GB");
  const [accountType, setAccountType] = useState<AccountType>("stocks_and_shares_isa");
  const [displayName, setDisplayName] = useState("Trading 212 ISA");
  const [filePaths, setFilePaths] = useState<string[]>([]);
  const [pickerError, setPickerError] = useState("");
  const [result, setResult] = useState<ImportSummary | null>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
  }, [open]);

  const effectiveSelectedId = selectedId || accounts.data?.[0]?.id || "";
  const selectedAccount = accounts.data?.find((account) => account.id === effectiveSelectedId);
  const robinhoodUs = selectedAccount?.broker === "robinhood" && selectedAccount.jurisdiction === "US";
  const robinhoodUk = selectedAccount?.broker === "robinhood" && selectedAccount.jurisdiction === "GB";
  const fileType = robinhoodUk ? "PDF" : "CSV";
  const importAvailable = Boolean(selectedAccount) && !robinhoodUs;

  const createMutation = useMutation({
    mutationFn: createAccount,
    onSuccess: async (account) => {
      await queryClient.invalidateQueries({ queryKey: ["accounts"] });
      await queryClient.invalidateQueries({ queryKey: ["portfolio-summary"] });
      selectAccount(account.id);
      if (window.matchMedia?.("(max-width: 640px)").matches) {
        importFormRef.current?.scrollIntoView({ block: "start" });
      }
    },
  });
  const importMutation = useMutation({
    mutationFn: async ({ account, sources }: { account: Account; sources: string[] }) => {
      const results: ImportResult[] = [];
      for (const source of sources) {
        try {
          results.push(await importBrokerFile(account, source));
        } catch (error) {
          const completed = results.length ? `${results.length} of ${sources.length} files processed. ` : "";
          throw new Error(`${completed}${fileName(source)}: ${errorMessage(error)}`, { cause: error });
        }
      }
      const latest = results.reduce((current, item) => item.coverage_end >= current.coverage_end ? item : current);
      return {
        ...latest,
        coverage_start: results.map((item) => item.coverage_start).sort()[0]!,
        coverage_end: results.map((item) => item.coverage_end).sort().at(-1)!,
        events_added: results.reduce((total, item) => total + item.events_added, 0),
        warnings: [...new Set(results.flatMap((item) => item.warnings))],
        reportedStatements: [...new Map(results
          .filter((item) => item.statement?.reported_tables?.length)
          .map((item) => [item.batch_id, item])).values()],
      };
    },
    onSuccess: setResult,
    onSettled: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["portfolio-summary"] }),
        queryClient.invalidateQueries({ queryKey: ["holdings"] }),
        queryClient.invalidateQueries({ queryKey: ["activity"] }),
        queryClient.invalidateQueries({ queryKey: ["income"] }),
        queryClient.invalidateQueries({ queryKey: ["valuation"] }),
        queryClient.invalidateQueries({ queryKey: ["allocation"] }),
        queryClient.invalidateQueries({ queryKey: ["reconciliation"] }),
        queryClient.invalidateQueries({ queryKey: ["total-return"] }),
        queryClient.invalidateQueries({ queryKey: ["performance"] }),
      ]);
    },
  });

  const busy = createMutation.isPending || importMutation.isPending;
  const importFeedback = pickerError || (importMutation.isError ? importMutation.error.message : "");
  useEffect(() => {
    if (importFeedback) feedbackRef.current?.scrollIntoView?.({ block: "nearest" });
  }, [importFeedback]);

  function selectAccount(accountId: string) {
    setSelectedId(accountId);
    setFilePaths([]);
    setPickerError("");
    importMutation.reset();
  }

  function handleCreate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    createMutation.mutate({ broker, jurisdiction, account_type: accountType, display_name: displayName.trim() });
  }

  function handleImport(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (selectedAccount && importAvailable && filePaths.length > 0 && !importMutation.isPending) {
      importMutation.mutate({ account: selectedAccount, sources: filePaths });
    }
  }

  async function chooseFile() {
    setPickerError("");
    try {
      const selected = await openFileDialog({
        multiple: true,
        directory: false,
        filters: [robinhoodUk ? { name: "Robinhood UK statement", extensions: ["pdf"] } : { name: "Broker CSV export", extensions: ["csv"] }],
      });
      if (selected && dialogRef.current?.open) {
        setFilePaths(Array.isArray(selected) ? selected : [selected]);
        importMutation.reset();
      }
    } catch (error) {
      if (dialogRef.current?.open) setPickerError(errorMessage(error));
    }
  }

  function close() {
    setResult(null);
    setFilePaths([]);
    setPickerError("");
    importMutation.reset();
    createMutation.reset();
    onClose();
  }
  const accountTypeOptions: Array<{ value: AccountType; label: string }> = broker === "robinhood"
    ? jurisdiction === "GB"
      ? [{ value: "individual_brokerage", label: "Individual brokerage" }, { value: "stocks_and_shares_isa", label: "Stocks & Shares ISA" }]
      : [{ value: "individual_brokerage", label: "Individual brokerage" }, { value: "joint_jtwros", label: "Joint investing (JTWROS)" }, { value: "traditional_ira", label: "Traditional IRA" }, { value: "roth_ira", label: "Roth IRA" }, { value: "custodial_utma", label: "Custodial (UTMA)" }]
    : [{ value: "stocks_and_shares_isa", label: "Stocks & Shares ISA" }, { value: "invest", label: "Invest" }];
  function defaultAccountName(nextBroker: Broker, nextJurisdiction: Account["jurisdiction"], nextType: AccountType) {
    if (nextBroker === "trading_212") return `Trading 212 ${nextType === "stocks_and_shares_isa" ? "ISA" : "Invest"}`;
    if (nextBroker === "ibkr") return `IBKR ${nextType === "stocks_and_shares_isa" ? "ISA" : "Invest"}`;
    const names: Partial<Record<AccountType, string>> = {
      individual_brokerage: nextJurisdiction === "US" ? "Robinhood Individual" : "Robinhood UK Brokerage",
      stocks_and_shares_isa: "Robinhood UK ISA",
      joint_jtwros: "Robinhood Joint",
      traditional_ira: "Robinhood Traditional IRA",
      roth_ira: "Robinhood Roth IRA",
      custodial_utma: "Robinhood Custodial",
    };
    return names[nextType] ?? "Robinhood account";
  }
  function changeBroker(nextBroker: Broker) {
    setBroker(nextBroker);
    setJurisdiction("GB");
    const nextType = nextBroker === "robinhood" ? "individual_brokerage" : "stocks_and_shares_isa";
    setAccountType(nextType);
    setDisplayName(defaultAccountName(nextBroker, "GB", nextType));
  }
  function changeJurisdiction(nextJurisdiction: Account["jurisdiction"]) {
    setJurisdiction(nextJurisdiction);
    setAccountType("individual_brokerage");
    setDisplayName(defaultAccountName("robinhood", nextJurisdiction, "individual_brokerage"));
  }
  function changeAccountType(nextType: AccountType) {
    setAccountType(nextType);
    setDisplayName(defaultAccountName(broker, jurisdiction, nextType));
  }

  return (
    <dialog ref={dialogRef} className="import-dialog" aria-labelledby="import-dialog-title" onClose={close} onCancel={(event) => {
      if (busy) event.preventDefault();
    }}>
      <div className="dialog-topline">
        <div><span className="section-kicker">Your files stay on this Mac</span><h2 id="import-dialog-title">Import account history</h2></div>
        <button type="button" className="dialog-close" onClick={close} disabled={busy} aria-label="Close import dialog">×</button>
      </div>

      {result ? (
        <section className="import-success" aria-live="polite">
          <span aria-hidden="true">✓</span>
          <h3>{result.statement ? "Statement processed" : result.events_added === 0 ? "Import checked" : "Import complete"}</h3>
          <p>{result.events_added === 0 ? "No new transactions were added." : `Added ${result.events_added.toLocaleString()} activity ${result.events_added === 1 ? "record" : "records"}.`}</p>
          <dl><div><dt>First date</dt><dd>{result.coverage_start}</dd></div><div><dt>Last date</dt><dd>{result.coverage_end}</dd></div></dl>
          {result.statement && (
            <dl className="statement-closing" aria-label="Closing figures from the latest statement">
              <div><dt>Closing positions</dt><dd>{result.statement.positions}</dd></div>
              {result.statement.closing_cash.map(({ label, currency, amount }) => (
                <div key={label}><dt>{label}</dt><dd>{new Intl.NumberFormat(undefined, { style: "currency", currency }).format(Number(amount))}</dd></div>
              ))}
            </dl>
          )}
          {result.warnings.map((warning) => <small key={warning}>{warning}</small>)}
          {result.reportedStatements.length > 0 && (
            <div className="statement-reported">
              <small>FX and pending trades are saved as reported. Portfolio calculations use settled account activity.</small>
              {result.reportedStatements.flatMap((statement) => statement.statement?.reported_tables?.map((table) => {
                const label = `${table.title} · ${statement.coverage_end}`;
                return <details key={`${statement.batch_id}:${table.title}`}>
                  <summary>{label} ({table.rows.length.toLocaleString()})</summary>
                  <div className="statement-table-scroll" role="region" tabIndex={0} aria-label={label}>
                    <table aria-label={label}>
                      <thead><tr>{table.columns.map((column) => <th key={column} scope="col">{column}</th>)}</tr></thead>
                      <tbody>{table.rows.map((row, index) => <tr key={index}>{row.map((value, column) => <td key={column}>{value}</td>)}</tr>)}</tbody>
                      <tfoot><tr>{table.totals.map((value, column) => <td key={column}>{value}</td>)}</tr></tfoot>
                    </table>
                  </div>
                </details>;
              }) ?? [])}
            </div>
          )}
          <button className="primary-button" type="button" onClick={close}>Done</button>
        </section>
      ) : (
        <div className="dialog-columns">
          <form onSubmit={handleCreate}>
            <div className="form-number">1</div>
            <h3>Create an account</h3>
            <p>Create each account separately so their investments and tax treatment never get mixed together.</p>
            <label>Broker<select value={broker} onChange={(event) => changeBroker(event.target.value as Broker)}><option value="trading_212">Trading 212</option><option value="ibkr">Interactive Brokers</option><option value="robinhood">Robinhood</option></select></label>
            {broker === "robinhood" && <label>Region<select value={jurisdiction} onChange={(event) => changeJurisdiction(event.target.value as Account["jurisdiction"])}><option value="GB">United Kingdom</option><option value="US">United States</option></select></label>}
            <label>Account type<select value={accountType} onChange={(event) => changeAccountType(event.target.value as AccountType)}>{accountTypeOptions.map((option) => <option value={option.value} key={option.value}>{option.label}</option>)}</select></label>
            <label>Account name<input value={displayName} maxLength={160} required onChange={(event) => setDisplayName(event.target.value)} /></label>
            <button type="submit" className="secondary-button" disabled={busy || !displayName.trim()}>{createMutation.isPending ? "Creating…" : "Create account"}</button>
            {createMutation.isError && <small className="form-error" role="alert">{errorMessage(createMutation.error)}</small>}
          </form>

          <form ref={importFormRef} onSubmit={handleImport}>
            <div className="form-number">2</div>
            <h3>{robinhoodUk ? "Choose a monthly PDF statement" : "Choose an exported CSV file"}</h3>
            <p>{robinhoodUk ? "In Robinhood, open Reports and statements and download the monthly statement for this account." : robinhoodUs ? "US Robinhood activity import is currently unavailable." : "Worthweave checks the file on this Mac and will not import the same file twice."}</p>
            <label>Import into<select value={effectiveSelectedId} required disabled={busy} onChange={(event) => selectAccount(event.target.value)}><option value="" disabled>Select an account</option>{accounts.data?.map((account) => <option value={account.id} key={account.id}>{account.display_name}</option>)}</select></label>
            <button className="file-drop" type="button" disabled={busy || !importAvailable} onClick={chooseFile}><span>{filePaths.length > 1 ? `${filePaths.length} ${fileType} files selected` : filePaths[0] ? fileName(filePaths[0]) : `Choose ${fileType} files`}</span><small>Select one or several exports · up to 50 MB each</small></button>
            <button type="submit" className="primary-button" disabled={!importAvailable || filePaths.length === 0 || busy}>{importMutation.isPending ? `Checking ${filePaths.length} file${filePaths.length === 1 ? "" : "s"}…` : `Import ${filePaths.length > 1 ? `${filePaths.length} files` : "file"}`}</button>
            {importFeedback && <small ref={feedbackRef} className="form-error import-error" role="alert">{importFeedback}</small>}
          </form>
        </div>
      )}
      <p className="dialog-privacy"><span>●</span> You never need to share your broker password.</p>
    </dialog>
  );
}
