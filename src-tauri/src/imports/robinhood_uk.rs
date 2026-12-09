//! The two UK monthly statement layouts share tables but vary the column positions.
use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use rusqlite::{Transaction, params};
use rust_decimal::Decimal;
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{Event, ParsedImport, PositionSnapshot, exact_value, hex};
use crate::{
    error::{Result, WorthweaveError},
    models::{StatementCash, StatementSummary, StatementTable},
};

fn invalid(message: impl Into<String>) -> WorthweaveError {
    WorthweaveError::Pdf(message.into())
}

struct Cell {
    x: f64,
    text: String,
}
type Line = Vec<Cell>;
type Page = Vec<Line>;

#[cfg(target_os = "macos")]
mod pdfkit;

#[derive(Serialize)]
struct CashBalance {
    label: &'static str,
    currency: &'static str,
    opening: Decimal,
    closing: Decimal,
}

pub(super) struct Statement {
    start: NaiveDate,
    end: NaiveDate,
    cash: Vec<CashBalance>,
    positions: usize,
    reported_tables: Vec<StatementTable>,
}

impl Statement {
    pub(super) fn check_destination(
        &self,
        db: &Transaction<'_>,
        account: &str,
        batch: &str,
    ) -> Result<()> {
        let overlap: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM robinhood_uk_statement_cash c
              JOIN import_batches b ON b.id=c.import_batch_id
              WHERE b.account_id=?1 AND b.id<>?2 AND b.coverage_start<=?4 AND b.coverage_end>=?3)",
            params![account, batch, self.start.to_string(), self.end.to_string()],
            |row| row.get(0),
        )?;
        if overlap {
            return Err(invalid(
                "a different statement already covers this period in the destination account",
            ));
        }
        let snapshot: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM broker_position_snapshots
              WHERE account_id=?1 AND report_date=?3 AND import_batch_id<>?2)",
            params![account, batch, self.end.to_string()],
            |row| row.get(0),
        )?;
        if snapshot {
            return Err(invalid(
                "a separate positions snapshot already exists for this statement's closing date",
            ));
        }
        Ok(())
    }

    pub(super) fn save(&self, db: &Transaction<'_>, batch: &str) -> Result<()> {
        let balances = serde_json::to_string(&self.cash)
            .map_err(|_| invalid("could not save statement balances"))?;
        db.execute(
            "INSERT OR IGNORE INTO robinhood_uk_statement_cash (import_batch_id,balances) VALUES (?1,?2)",
            params![batch, balances],
        )?;
        if !self.reported_tables.is_empty() {
            let tables = serde_json::to_string(&self.reported_tables)
                .map_err(|_| invalid("could not save the reported statement tables"))?;
            db.execute(
                "INSERT OR IGNORE INTO robinhood_uk_statement_tables (import_batch_id,reported_tables) VALUES (?1,?2)",
                params![batch, tables],
            )?;
        }
        Ok(())
    }

    pub(super) fn summary(&self) -> StatementSummary {
        StatementSummary {
            positions: self.positions,
            reported_tables: self.reported_tables.clone(),
            closing_cash: self
                .cash
                .iter()
                .map(|balance| StatementCash {
                    label: balance.label,
                    currency: balance.currency,
                    amount: balance.closing.to_string(),
                })
                .collect(),
        }
    }
}

pub(super) fn parse(bytes: &[u8], account_type: &str) -> Result<(ParsedImport, Statement)> {
    #[cfg(target_os = "macos")]
    {
        parse_pages(&pdfkit::pages(bytes)?, account_type)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (bytes, account_type);
        Err(invalid("PDF statement import requires macOS"))
    }
}

fn full(line: &Line) -> String {
    line.iter()
        .map(|cell| cell.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn date(text: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(text, "%d/%m/%Y").map_err(|_| invalid("invalid statement date"))
}

fn number(text: &str) -> Result<Decimal> {
    let value: Decimal = text
        .replace(',', "")
        .parse()
        .map_err(|_| invalid("invalid amount or quantity"))?;
    if value.scale() > 12 || value.abs() > Decimal::from(1_000_000_000_000_i64) {
        return Err(invalid("amount or quantity exceeds statement limits"));
    }
    Ok(value)
}

fn money(text: &str) -> Result<(&'static str, Decimal)> {
    let text = text.trim().trim_end_matches('*');
    let (text, negative) = match text.strip_prefix('-') {
        Some(amount) => (amount, true),
        None => match text
            .strip_prefix('(')
            .and_then(|amount| amount.strip_suffix(')'))
        {
            Some(amount) => (amount, true),
            None => (text, false),
        },
    };
    let (currency, number_text) = if let Some(number) = text.strip_prefix('$') {
        ("USD", number)
    } else if let Some(number) = text.strip_prefix('£') {
        ("GBP", number)
    } else {
        return Err(invalid("expected a GBP or USD amount"));
    };
    number(number_text).map(|amount| (currency, if negative { -amount } else { amount }))
}

fn cash(cover: &Page, isa: bool) -> Result<Vec<CashBalance>> {
    let labels: &[(&str, &str)] = if isa {
        &[
            ("GBP Cash Balance", "GBP"),
            ("Pending GBP Conversion", "USD"),
        ]
    } else {
        &[("GBP Cash Balance", "GBP"), ("USD Cash Balance", "USD")]
    };
    labels
        .iter()
        .map(|&(label, currency)| {
            let amounts = cover
                .iter()
                .map(full)
                .find_map(|row| row.strip_prefix(label).map(|rest| rest.trim().to_owned()))
                .ok_or_else(|| invalid("missing opening or closing cash balances"))?;
            let mut amounts = amounts.split_whitespace();
            let (opening_ccy, opening) = money(amounts.next().unwrap_or_default())?;
            let (closing_ccy, closing) = money(amounts.next().unwrap_or_default())?;
            if opening_ccy != currency || closing_ccy != currency {
                return Err(invalid("cash balance currency differs from its label"));
            }
            Ok(CashBalance {
                label,
                currency,
                opening,
                closing,
            })
        })
        .collect()
}

fn table_start(line: &Line, headers: &[&str]) -> Option<Vec<f64>> {
    headers
        .iter()
        .map(|header| {
            line.iter()
                .find(|cell| cell.text == *header)
                .map(|cell| cell.x)
        })
        .collect()
}

fn columns(line: &Line, anchors: &[f64]) -> Vec<String> {
    let mut result = vec![String::new(); anchors.len()];
    for cell in line {
        let index = anchors
            .partition_point(|x| *x <= cell.x + 3.0)
            .saturating_sub(1);
        if !result[index].is_empty() {
            result[index].push(' ');
        }
        result[index].push_str(&cell.text);
    }
    result
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Portfolio,
    Activity,
    Pending,
    Fx,
}

const HOLDINGS: &[&str] = &[
    "Sym/Cusip",
    "Acct Type",
    "Qty",
    "Price",
    "Mkt Value",
    "% of Total Portfolio",
];
const ACTIVITY: &[&str] = &[
    "Description",
    "Symbol",
    "Acct Type",
    "Transaction",
    "Date",
    "Qty",
    "Price",
    "Debit",
    "Credit",
];
const PENDING: &[&str] = &[
    "Description",
    "Acct Type",
    "Transaction",
    "Trade Date",
    "Settle Date",
    "Qty",
    "Price",
    "Debit",
    "Credit",
];
const FX: &[&str] = &[
    "Description",
    "Symbol",
    "Acct Type",
    "Date",
    "FX Rate",
    "Debit",
    "Credit",
];

fn tables(pages: &[Page]) -> Result<BTreeMap<Section, Vec<Vec<String>>>> {
    let mut tables = BTreeMap::<Section, Vec<Vec<String>>>::new();
    for page in pages.iter().skip(1) {
        let Some(heading) = page
            .iter()
            .map(full)
            .find(|line| !line.starts_with("Page "))
        else {
            continue;
        };
        let (section, headers) = match heading.as_str() {
            "Portfolio Summary" => (Section::Portfolio, HOLDINGS),
            "Account Activity" => (Section::Activity, ACTIVITY),
            "Executed Trades Pending Settlement" => (Section::Pending, PENDING),
            "FX Activity" => (Section::Fx, FX),
            _ => continue,
        };
        let mut rows = page.iter();
        let Some(mut anchors) = rows.find_map(|row| table_start(row, headers)) else {
            return Err(invalid("unrecognised Robinhood table columns"));
        };
        if section == Section::Portfolio {
            anchors.insert(0, 0.0);
        }
        let rows_out = tables.entry(section).or_default();
        for row in rows {
            let fields = columns(row, &anchors);
            if fields[0].starts_with('*') {
                break;
            }
            if fields.iter().skip(1).all(String::is_empty) {
                if let Some(previous) = rows_out
                    .last_mut()
                    .filter(|previous| !previous[0].starts_with("Total "))
                {
                    previous[0].push(' ');
                    previous[0].push_str(&fields[0]);
                }
                continue;
            }
            rows_out.push(fields);
        }
    }
    Ok(tables)
}

fn ticker(text: &str) -> Result<&str> {
    if text.is_empty()
        || text.len() > 16
        || !text
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
    {
        Err(invalid("unrecognised instrument symbol"))
    } else {
        Ok(text)
    }
}

fn holdings(rows: &[Vec<String>], end: NaiveDate) -> Result<Vec<PositionSnapshot>> {
    let mut positions: BTreeMap<&str, (&str, Decimal, Decimal, Decimal)> = BTreeMap::new();
    let mut reported = None;
    for row in rows {
        let label = row[0].trim_end_matches([' ', '*']);
        match label {
            "Total Securities" => {
                if reported.replace(money(&row[5])?).is_some() {
                    return Err(invalid("multiple securities totals"));
                }
            }
            "Net Cash Balance"
            | "Brokerage Cash Balance"
            | "Deposit Sweep Balance"
            | "Total Priced Portfolio" => {}
            _ => {
                let symbol = ticker(&row[1])?;
                let quantity = number(&row[3])?;
                let (price_ccy, price) = money(&row[4])?;
                let (value_ccy, value) = money(&row[5])?;
                if quantity <= Decimal::ZERO
                    || price < Decimal::ZERO
                    || price_ccy != "USD"
                    || value_ccy != "USD"
                {
                    return Err(invalid("unexpected closing position quantity or currency"));
                }
                // Displayed prices and market values are rounded separately.
                let half_unit = Decimal::new(5, price.scale() + 1);
                if (quantity * price - value).abs() > quantity * half_unit + Decimal::new(5, 3) {
                    return Err(invalid(
                        "a closing position value does not match its price and quantity",
                    ));
                }
                let position = positions.entry(symbol).or_insert((
                    &row[0],
                    Decimal::ZERO,
                    price,
                    Decimal::ZERO,
                ));
                if position.2 != price {
                    return Err(invalid(
                        "conflicting closing prices for the same instrument",
                    ));
                }
                position.1 += quantity;
                position.3 += value;
            }
        }
    }
    let total = positions.values().map(|p| p.3).sum::<Decimal>();
    if reported.is_none_or(|(currency, amount)| {
        currency != "USD"
            || (amount - total).abs()
                > Decimal::new(i64::try_from(positions.len()).unwrap_or(i64::MAX), 2)
    }) {
        return Err(invalid(
            "closing securities do not reconcile to the statement total",
        ));
    }
    Ok(positions
        .into_iter()
        .map(
            |(symbol, (name, quantity, price, value))| PositionSnapshot {
                report_date: end,
                instrument_id: format!("robinhood:GB:{symbol}"),
                quantity: exact_value(quantity, None),
                symbol: Some(symbol.into()),
                name: Some(name.into()),
                asset_class: None,
                market_price: (!price.is_zero()).then(|| exact_value(price, None)),
                price_currency: Some("USD".into()),
                cost_basis: None,
                position_value: Some(exact_value(value, Some(2))),
            },
        )
        .collect())
}

fn sides(row: &[String]) -> Result<(&'static str, Decimal, Decimal)> {
    let debit = &row[row.len() - 2];
    let credit = &row[row.len() - 1];
    let (dr_ccy, dr) = if debit.is_empty() {
        ("", Decimal::ZERO)
    } else {
        money(debit)?
    };
    let (cr_ccy, cr) = if credit.is_empty() {
        ("", Decimal::ZERO)
    } else {
        money(credit)?
    };
    if dr < Decimal::ZERO
        || cr < Decimal::ZERO
        || (!dr_ccy.is_empty() && !cr_ccy.is_empty() && dr_ccy != cr_ccy)
    {
        return Err(invalid("unexpected debit or credit amounts"));
    }
    Ok((if dr_ccy.is_empty() { cr_ccy } else { dr_ccy }, dr, cr))
}

fn activity(rows: &[Vec<String>], start: NaiveDate, end: NaiveDate) -> Result<Vec<Event>> {
    let mut totals = ("USD", Decimal::ZERO, Decimal::ZERO);
    let mut reported = None;
    let mut counts = HashMap::new();
    let mut trade_sides = HashMap::new();
    let mut events = Vec::new();
    for row in rows {
        let (currency, debit, credit) = sides(row)?;
        if row[0] == "Total USD Funds Paid and Received" {
            if row[7].is_empty() || row[8].is_empty() {
                return Err(invalid("missing activity debit or credit total"));
            }
            if reported.replace((currency, debit, credit)).is_some() {
                return Err(invalid("multiple activity totals"));
            }
            continue;
        }
        let event_date = date(&row[4])?;
        if !(start..=end).contains(&event_date)
            || (debit.is_zero() == credit.is_zero())
            || currency != "USD"
        {
            return Err(invalid("unexpected activity date, amount, or currency"));
        }
        totals.1 += debit;
        totals.2 += credit;
        let cash = credit - debit;
        let (event_type, quantity) = match row[3].as_str() {
            "Buy" | "Sell" => {
                let quantity = number(&row[5])?;
                let buy = row[3] == "Buy";
                if quantity <= Decimal::ZERO || buy != cash.is_sign_negative() || row[1].is_empty()
                {
                    return Err(invalid("unexpected trade sign, symbol or quantity"));
                }
                if trade_sides
                    .insert((event_date, &row[1]), buy)
                    .is_some_and(|previous| previous != buy)
                {
                    return Err(invalid(
                        "buy and sell activity on the same day has no execution time",
                    ));
                }
                (
                    if buy { "buy" } else { "sell" },
                    Some(exact_value(quantity, None)),
                )
            }
            "INT" if credit > Decimal::ZERO => ("interest", None),
            "CDIV" if credit > Decimal::ZERO => ("dividend", None),
            _ => return Err(invalid("unverified Account Activity transaction type")),
        };
        let symbol = (!row[1].is_empty()).then(|| ticker(&row[1])).transpose()?;
        let fingerprint = hex(&Sha256::digest(row.join("\u{1f}")));
        let count = counts.entry(fingerprint.clone()).or_insert(0);
        *count += 1;
        events.push(Event {
            source_id: format!("robinhood-uk:{fingerprint}:{count}"),
            event_type,
            occurred_at: format!("{event_date}T00:00:00"),
            description: row[0].clone(),
            amount: Some(exact_value(cash.abs(), Some(2))),
            currency: Some(currency.into()),
            quantity,
            native_amount: Some(exact_value(cash, Some(2))),
            native_currency: Some(currency.into()),
            broker_fx_rate: None,
            instrument_id: symbol.map(|ticker| format!("robinhood:GB:{ticker}")),
            symbol: symbol.map(String::from),
            name: None,
            asset_class: None,
        });
    }
    if reported != Some(totals) {
        return Err(invalid(
            "account activity does not reconcile to the statement totals",
        ));
    }
    Ok(events)
}

fn reported_table(
    mut rows: Vec<Vec<String>>,
    title: &'static str,
    columns: &'static [&'static str],
    total_label: &str,
) -> Result<Option<StatementTable>> {
    let totals = rows
        .pop()
        .filter(|row| row[0] == total_label)
        .ok_or_else(|| invalid(format!("missing or misplaced totals in {title}")))?;
    if rows.is_empty() {
        let (currency, debit, credit) = sides(&totals)?;
        if currency == "USD"
            && debit.is_zero()
            && credit.is_zero()
            && totals[columns.len() - 2..]
                .iter()
                .all(|value| !value.is_empty())
        {
            return Ok(None);
        }
        return Err(invalid(format!(
            "{title} reports amounts without any readable rows"
        )));
    }
    if rows
        .iter()
        .any(|row| row[0].is_empty() || row[0] == total_label)
        || rows
            .iter()
            .chain([&totals])
            .flatten()
            .any(|value| value.chars().count() > 4096)
    {
        return Err(invalid(format!("unrecognised rows in {title}")));
    }
    // Keep source strings because the broker's units, fee treatment and matching
    // rules for these sections are unverified. They are not ledger events.
    Ok(Some(StatementTable {
        title,
        columns,
        rows,
        totals,
    }))
}

fn parse_pages(pages: &[Page], account_type: &str) -> Result<(ParsedImport, Statement)> {
    let cover = pages
        .first()
        .ok_or_else(|| invalid("the document has no statement pages"))?;
    let lines = cover.iter().map(full).collect::<Vec<_>>();
    let isa = lines
        .iter()
        .any(|line| line.contains("Stocks & Shares ISA Account #:"));
    let individual = lines
        .iter()
        .any(|line| line.contains("Individual Account #:"));
    if !lines.iter().any(|line| line.contains("robinhood.com")) || isa == individual {
        return Err(invalid(
            "expected a Robinhood UK monthly brokerage or ISA statement",
        ));
    }
    if (isa && account_type != "stocks_and_shares_isa")
        || (individual && account_type != "individual_brokerage")
    {
        return Err(invalid(
            "the statement account type does not match the destination account",
        ));
    }
    let (start, end) = cover
        .iter()
        .flatten()
        .filter_map(|cell| cell.text.split_once(" to "))
        .find_map(|(a, b)| Some((date(a).ok()?, date(b).ok()?)))
        .filter(|(start, end)| start <= end && (*end - *start).num_days() < 32)
        .ok_or_else(|| invalid("missing or invalid monthly statement period"))?;
    let cash = cash(cover, isa)?;
    let mut tables = tables(pages)?;
    let mut take = |key| {
        tables
            .remove(&key)
            .ok_or_else(|| invalid("missing required statement table"))
    };
    let positions = holdings(&take(Section::Portfolio)?, end)?;
    let events = activity(&take(Section::Activity)?, start, end)?;
    let reported_tables = [
        reported_table(
            take(Section::Fx)?,
            "FX activity",
            FX,
            "Total USD Funds Paid and Received",
        )?,
        reported_table(
            take(Section::Pending)?,
            "Trades pending settlement",
            PENDING,
            "Total Executed Trades Pending Settlement",
        )?,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let statement = Statement {
        start,
        end,
        cash,
        positions: positions.len(),
        reported_tables,
    };
    let parsed = ParsedImport {
        start, end, events, positions,
        warnings: vec!["Closing quantities come from the statement. Import earlier activity for any missing cost basis. Reported cash is kept separately from investment valuation.".into()],
    };
    Ok((parsed, statement))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(fields: &[&str]) -> Line {
        fields
            .iter()
            .enumerate()
            .filter(|(_, field)| !field.is_empty())
            .map(|(column, field)| Cell {
                x: column as f64 * 80.0,
                text: (*field).into(),
            })
            .collect()
    }

    fn statements() -> Vec<Page> {
        vec![
            vec![
                line(&["support@robinhood.com", "01/06/2026 to 30/06/2026"]),
                line(&["Individual Account #: *****4321"]),
                line(&["GBP Cash Balance", "£10.00", "£10.00"]),
                line(&["USD Cash Balance", "$20.00", "$20.25"]),
            ],
            vec![
                line(&["Portfolio Summary"]),
                line(&[
                    "Securities Held in Account",
                    "Sym/Cusip",
                    "Acct Type",
                    "Qty",
                    "Price",
                    "Mkt Value",
                    "% of Total Portfolio",
                ]),
                line(&[
                    "Example Company",
                    "EXMP",
                    "Cash",
                    "2.5",
                    "$4.00",
                    "$10.00",
                    "25%",
                ]),
                line(&["Total Securities", "", "", "", "", "$10.00"]),
            ],
            vec![
                line(&["Account Activity"]),
                line(ACTIVITY),
                line(&[
                    "Interest Payment",
                    "",
                    "Sweep",
                    "INT",
                    "30/06/2026",
                    "",
                    "",
                    "",
                    "$0.25",
                ]),
                line(&[
                    "Total USD Funds Paid and Received",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "$0.00",
                    "$0.25",
                ]),
            ],
            vec![
                line(&["Executed Trades Pending Settlement"]),
                line(PENDING),
                line(&[
                    "Total Executed Trades Pending Settlement",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "$0.00",
                    "$0.00",
                ]),
            ],
            vec![
                line(&["FX Activity"]),
                line(FX),
                line(&[
                    "Total USD Funds Paid and Received",
                    "",
                    "",
                    "",
                    "",
                    "$0.00",
                    "$0.00",
                ]),
            ],
        ]
    }

    #[test]
    fn validates_statement_type_and_keeps_cash_separate_from_positions() {
        let pages = statements();
        let (parsed, statement) = parse_pages(&pages, "individual_brokerage").unwrap();
        assert_eq!(parsed.end.to_string(), "2026-06-30");
        assert_eq!(statement.summary().closing_cash[1].amount, "20.25");
        assert_eq!(parsed.positions[0].instrument_id, "robinhood:GB:EXMP");
        assert_eq!(parsed.positions[0].cost_basis, None);
        assert_eq!(parsed.events.len(), 1);
        assert_eq!(parsed.events[0].event_type, "interest");
        assert!(parse_pages(&pages, "stocks_and_shares_isa").is_err());
    }

    #[test]
    fn refuses_inconsistent_activity_totals_and_missing_fx_rows() {
        let mut pages = statements();
        pages[2][3].last_mut().unwrap().text = "$0.24".into();
        let Err(err) = parse_pages(&pages, "individual_brokerage") else {
            panic!("activity total accepted")
        };
        assert!(err.to_string().contains("does not reconcile"));

        let mut pages = statements();
        pages[4][2].last_mut().unwrap().text = "$0.01".into();
        let Err(err) = parse_pages(&pages, "individual_brokerage") else {
            panic!("nonzero FX accepted")
        };
        assert!(err.to_string().contains("without any readable rows"));
    }

    #[test]
    fn preserves_reported_fx_and_pending_trades_without_adding_ledger_events() {
        let mut pages = statements();
        let fx_row = [
            "GBP to USD conversion",
            "",
            "Cash",
            "29/06/2026",
            "1.2750",
            "£25.00",
            "$31.88",
        ];
        let pending_row = [
            "Example Company",
            "Cash",
            "Buy",
            "30/06/2026",
            "01/07/2026",
            "2.5",
            "$4.00",
            "$10.00",
            "",
        ];
        pages[4].insert(2, line(&fx_row));
        pages[4][3].last_mut().unwrap().text = "$31.88".into();
        pages[3].insert(2, line(&pending_row));
        let (parsed, statement) = parse_pages(&pages, "individual_brokerage").unwrap();
        assert_eq!(parsed.events.len(), 1);
        assert_eq!(parsed.events[0].event_type, "interest");
        assert_eq!(parsed.positions.len(), 1);
        assert_eq!(statement.reported_tables[0].rows[0], fx_row);
        assert_eq!(statement.reported_tables[1].rows[0], pending_row);
        assert_eq!(statement.reported_tables[0].totals[6], "$31.88");

        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE robinhood_uk_statement_cash (import_batch_id TEXT PRIMARY KEY, balances TEXT);
             CREATE TABLE robinhood_uk_statement_tables (import_batch_id TEXT PRIMARY KEY, reported_tables TEXT);").unwrap();
        let transaction = db.transaction().unwrap();
        statement.save(&transaction, "statement-1").unwrap();
        statement.save(&transaction, "statement-1").unwrap();
        let stored: String = transaction.query_row(
            "SELECT reported_tables FROM robinhood_uk_statement_tables WHERE import_batch_id = 'statement-1'",
            [], |row| row.get(0),
        ).unwrap();
        let tables: serde_json::Value = serde_json::from_str(&stored).unwrap();
        assert_eq!(tables[0]["rows"][0][5], "£25.00");
        assert_eq!(tables[1]["rows"][0][4], "01/07/2026");
    }
}
