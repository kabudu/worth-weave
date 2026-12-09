# Broker data imports

## Supported sources

- Trading 212 transaction-history CSV exports with schema variations observed from 2020–2026.
- IBKR multi-section Activity Flex Query CSV exports produced by the Worthweave query configuration.

- Robinhood US Account activity CSV reports with the nine-column activity format.

### Robinhood US Account activity reports

In Robinhood, open **Account → Reports and statements → Reports → Generate new report**. Select the account and export its full activity history as CSV. In Worthweave, choose **Import data** and select the matching US account. The report does not carry an account identifier, so check the destination each time. [Robinhood US export instructions](https://robinhood.com/us/en/support/articles/finding-your-reports-and-statements/)

- This format supports stock and ETF purchases and sales, cash dividends and reinvestment purchases, interest, ACH transfers, supported fees and dividend withholding in USD. The importer preserves fractional shares and the signed cash amount.
- Options: import long and short opens, closes and expiries. For physical exercises or assignments, include the option and share delivery in the same export. Worthweave matches one 100-share delivery per contract at the strike and moves the premium into the share transaction. Adjusted contracts, cash settlement and missing or ambiguous legs are rejected. Enter any manual option quote as the value of one contract.
- Forward and reverse splits need an explicit ratio in the file. Worthweave preserves total cost basis and adjusts share quantity before same-day trades. Split rows with accompanying cash, conflicting ratios, and unsupported corporate actions are rejected.
- Reports omit execution IDs, position snapshots and current quotes. Overlapping exports are deduplicated by row and occurrence count. Import earlier purchases and option opening trades first. The importer rejects a sale beyond acquired shares or a date-only buy and sell of the same instrument where trade order cannot be established.
### Robinhood UK monthly statements

Download the monthly PDF in **Reports and statements**, then select the matching UK individual brokerage or Stocks and Shares ISA account in **Import data**. Worthweave checks the statement's account type and reads the selectable text locally on macOS. [Robinhood UK statement instructions](https://robinhood.com/gb/en/support/articles/reports-and-statements/)

- The importer checks the reported securities and activity totals, records month-end positions and available prices, and keeps reported opening and closing cash balances by currency. The import confirmation shows the latest statement's closing figures. Cash balances stay separate from invested portfolio value. Closing positions alone do not provide purchase cost basis.
- Supported activity includes standard USD stock buys and sells, USD cash dividends and interest from Account Activity. Sweep interest repeated in the supplemental sweep table is imported once. Files with unrecognised activity, unsettled trades or FX movements are rejected before saving.
- Keep each real account in its own Worthweave account. Statements show a masked account number, so check the selected account when you have multiple accounts of the same type. Reimporting the same file does not duplicate transactions. A different file covering an already imported period is rejected.

### Robinhood sync through SnapTrade

Connect Robinhood as **read-only** in the SnapTrade Personal dashboard and create a Personal API key. In Worthweave, open **Settings → Robinhood positions**, enter the client ID and consumer key, and select the matching brokerage account. Credentials stay in macOS Keychain. Worthweave sends signed read requests to SnapTrade and never asks for your Robinhood password. [SnapTrade Personal key setup](https://docs.snaptrade.com/docs/personal-api-key)

- **Refresh positions** updates supported stock, ETF and standard option positions, available quotes and basis, and broker-reported cash and account value. Worthweave displays the provider's position timestamp. SnapTrade may return cached data depending on the connection and plan.
- **Sync activity** imports supported stock and ETF trades and cash events from completed SnapTrade history when each record has a stable ID. Use one activity source per account to avoid duplicate events. Position refresh works with either source on dates without an existing statement snapshot.
- SnapTrade lists US and UK brokerage support. UK ISAs are excluded, and activity omits Robinhood stock rewards and bonuses. [SnapTrade coverage for Robinhood](https://support.snaptrade.com/Robinhood-7ecfeaa69a1c83eeab62815b026582aa)
- Disconnecting removes the local keychain credentials. Saved snapshots and activity stay in Worthweave.

## Current positions and repair imports

### Trading 212 API synchronisation

- Invest and Stocks and Shares ISA accounts may be connected independently through Trading 212's official Public API. Each account requires its own read-only API key pair.
- Worthweave requests an official Trading 212 history report containing orders, dividends, interest and cash transactions. The downloaded CSV is passed through the same bounded parser, immutable event store and duplicate checks as a manually selected export.
- The current positions endpoint supplies an authoritative daily position snapshot, cost basis, account-currency value and broker price. It does not replace imported transaction history for realised-return calculations.
- Synchronisation runs on launch when the last successful sync is at least 24 hours old. Report generation is asynchronous; Worthweave records the report identifier locally and checks it again after the provider's rate-limit interval.
- Network, authentication and rate-limit failures leave the last successful local dataset unchanged. CSV remains available for offline use, historical repair and schema troubleshooting.
- Disconnecting deletes the credentials from macOS Keychain and local connection metadata. It does not delete previously imported portfolio records.

### IBKR Flex Web Service synchronisation

IBKR Invest and ISA accounts may be connected independently in **Settings → Broker connections**. In IBKR Client Portal, enable Flex Web Service and create an **Activity Flex Query** with CSV output. Each query must contain exactly one IBKR account. Worthweave validates that account before committing a report and remembers its `ClientAccountID` for subsequent syncs.

For useful holdings, cost basis, income and return reporting, include:

- Account Information, with `ClientAccountID`, primary currency, account type and opening date.
- Trades, with stable trade identifiers, date/time, buy/sell, quantity, proceeds or net cash, currency, symbol, ISIN, contract ID, description and asset class.
- Cash Transactions, with stable transaction identifiers, date/time, amount, currency, type, description and instrument identifiers.
- Corporate Actions and Transfers, including their identifiers, dates, quantities, amounts, currencies and instrument identifiers.
- Open Positions at summary level, with report date, quantity, mark price, position value, cost basis, currency, symbol, description, ISIN, contract ID and asset class.

Worthweave stores the Flex token and numeric query ID in macOS Keychain, not SQLite. IBKR report generation is asynchronous, so a connection or sync may initially show **Preparing**. Worthweave preserves the report reference and checks it again without duplicating imported activity. Expired tokens, invalid query IDs, IP restrictions and rate limits are surfaced as actionable connection states. Manual CSV imports remain available for offline use and historical repair.

- When an IBKR export contains an open-positions section, its latest dated position snapshot is authoritative for current quantities. Transactions remain the source for cost basis and return attribution only when the imported history fully explains that quantity.
- IBKR instrument matching prefers ISIN, then contract ID, then a normalized symbol. Symbol-only trades are linked to the stronger identity from a position row in the same export when available.
- IBKR mark prices and their currencies are imported from the latest position rows as broker-provided market data. They are never treated as live quotes.
- Importing the same file again is idempotent. Worthweave does not duplicate events; it repairs missing instrument links and refreshes broker position and price data.
- The file picker accepts several CSV exports at once. Each file commits atomically; if a later file is invalid, earlier successful files remain and retrying the full selection is safe because repeated files use the repair path.
- Trading 212 transaction exports do not contain a current position snapshot. Worthweave derives their holdings from the complete imported transaction history and does not present the absence of a broker snapshot as a reconciliation failure.
- Corporate actions and security transfers are never inferred from ambiguous descriptions. If their exact effect is unavailable, current quantity comes from the broker snapshot and cost basis or return attribution remains explicitly incomplete.

Every destination account is created with an explicit jurisdiction and legal account type. Trading 212 exports do not carry account type, so the import form requires confirmation and the native command rejects a mismatch with the destination account.

## Safety behavior

- Files larger than 50 MiB are rejected before parsing.
- Only the basename of a selected filename is retained.
- A SHA-256 content hash prevents importing the same file twice into one account.
- Broker transaction identifiers prevent the same event being duplicated by overlapping exports.
- Parsing and validation occur before the ledger transaction commits.
- Coverage dates are stored per import batch so missing historical periods can be surfaced.
- Values are stored as exact signed coefficients and decimal scales; display formatting never changes ledger precision.

## Current normalization scope

Trading 212 activity rows are normalized into buys, sells, dividends, deposits, withdrawals, interest, fees, corporate actions, and other events. IBKR trades, cash transactions, corporate actions, and transfers are normalized. IBKR open-position sections are persisted as immutable broker snapshots for position comparison. Imported events drive holdings, average cost, income, valuation, allocation, and portfolio snapshots; incomplete history or market data remains explicit rather than estimated.
