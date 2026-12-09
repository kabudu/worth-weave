use std::collections::HashSet;

use chrono::{DateTime, Utc};
use rusqlite::{Connection, params};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{Instrument, Link, available, error, get, http_client, parts, valid_symbol};
use crate::error::Result;

const LIMIT: usize = 1000;
const MAX_TRANSACTIONS: usize = 50_000;
const SOURCE_PREFIX: &str = "robinhood-snaptrade:";

#[derive(Deserialize)]
struct Currency {
    code: String,
}

#[derive(Deserialize)]
struct Activity {
    transaction_id: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    date: DateTime<Utc>,
    description: String,
    instrument: Option<Instrument>,
    priced_in: Currency,
    amount: String,
    units: Option<String>,
}

#[derive(Deserialize)]
struct Pagination {
    offset: usize,
    total: usize,
}

#[derive(Deserialize)]
struct ActivityPage {
    data: Vec<Activity>,
    pagination: Pagination,
}

struct LedgerEvent {
    source: String,
    occurred_at: String,
    description: String,
    event_type: &'static str,
    amount: Decimal,
    currency: String,
    quantity: Option<Decimal>,
    ticker: Option<String>,
    name: Option<String>,
    asset_class: Option<&'static str>,
}

pub(crate) struct History(Vec<LedgerEvent>);

#[derive(Serialize)]
pub(crate) struct ActivityResult {
    pub(crate) events_added: usize,
}

fn event(row: Activity) -> Result<LedgerEvent> {
    let id = row.transaction_id.filter(|id| !id.is_empty() && id.len() <= 400)
        .ok_or_else(|| error("SnapTrade omitted a stable transaction identifier. Use an account activity export for this account."))?;
    let currency = row.priced_in.code;
    if !matches!(currency.as_str(), "USD" | "GBP") || row.description.chars().count() > 4096 {
        return Err(error(
            "SnapTrade returned an unsupported transaction currency or description",
        ));
    }
    let kind = match row.kind.as_str() {
        "BUY" | "REI" => "buy",
        "SELL" => "sell",
        "DIVIDEND" | "SUBSTITUTE_DIVIDEND" => "dividend",
        "INTEREST" => "interest",
        "CONTRIBUTION" => "deposit",
        "WITHDRAWAL" => "withdrawal",
        "FEE" => "fee",
        "TAX" => "tax",
        _ => {
            return Err(error(
                "SnapTrade returned activity requiring a broker CSV. No activity was saved.",
            ));
        }
    };
    let amount = Decimal::from_str_exact(&row.amount)
        .map_err(|_| error("SnapTrade returned an invalid transaction amount"))?;
    let outflow = matches!(kind, "buy" | "withdrawal" | "fee" | "tax");
    if amount.is_zero() || (outflow != (amount < Decimal::ZERO)) {
        return Err(error(
            "SnapTrade returned an unexpected amount for the transaction type",
        ));
    }
    let trade = matches!(kind, "buy" | "sell");
    let (ticker, name, asset_class) = if let Some(instrument) = row.instrument {
        let kind = match instrument.kind.as_str() {
            "stock" | "preferred_stock" | "adr" => Some("STK"),
            "etf" => Some("ETF"),
            _ if !trade => None,
            _ => {
                return Err(error(
                    "SnapTrade activity for this instrument requires a broker CSV",
                ));
            }
        };
        if trade && instrument.currency.as_deref() != Some(currency.as_str()) {
            return Err(error(
                "SnapTrade trade settlement currency differs from the instrument currency",
            ));
        }
        if kind.is_some() {
            (
                Some(valid_symbol(instrument.raw_symbol)?),
                instrument.description,
                kind,
            )
        } else {
            (None, None, None)
        }
    } else if trade {
        return Err(error(
            "SnapTrade did not identify an investment in the trade",
        ));
    } else {
        (None, None, None)
    };
    let quantity = if trade {
        let signed = row
            .units
            .and_then(|units| Decimal::from_str_exact(&units).ok())
            .filter(|quantity| !quantity.is_zero() && (kind == "sell" || *quantity > Decimal::ZERO))
            .ok_or_else(|| error("SnapTrade returned an invalid trade quantity"))?;
        Some(signed.abs())
    } else {
        None
    };
    Ok(LedgerEvent {
        source: format!("{SOURCE_PREFIX}{id}"),
        occurred_at: row.date.format("%Y-%m-%dT%H:%M:%S%.f").to_string(),
        description: row.description,
        event_type: kind,
        amount,
        currency,
        quantity,
        ticker,
        name,
        asset_class,
    })
}

pub(crate) async fn fetch(link: &Link) -> Result<History> {
    let client = http_client()?;
    let accounts = available(&client, &link.credentials).await?;
    let account = accounts
        .into_iter()
        .find(|entry| entry.id == link.external_id)
        .ok_or_else(|| error("Reconnect the read-only Robinhood account in SnapTrade"))?;
    let synced = account
        .sync_status
        .and_then(|status| status.transactions)
        .filter(|status| status.initial_sync_completed)
        .and_then(|status| status.last_successful_sync)
        .ok_or_else(|| error("SnapTrade is still preparing this account's transaction history"))?;
    let mut seen = HashSet::new();
    let mut events = Vec::new();
    let mut reported_total = None;
    let mut offset = 0;
    loop {
        let page: ActivityPage = get(
            &client,
            &link.credentials,
            &format!(
                "/accounts/{}/transactions?endDate={synced}&offset={offset}&limit={LIMIT}",
                link.external_id
            ),
        )
        .await?;
        let total = *reported_total.get_or_insert(page.pagination.total);
        if page.pagination.offset != offset
            || total != page.pagination.total
            || total > MAX_TRANSACTIONS
            || page.data.len() > LIMIT
            || page.data.len() > total.saturating_sub(offset)
            || (page.data.is_empty() && offset < total)
        {
            return Err(error(
                "SnapTrade history changed during paging or exceeded the limit. No activity was saved.",
            ));
        }
        offset += page.data.len();
        for row in page.data {
            let event = event(row)?;
            if !seen.insert(event.source.clone()) {
                return Err(error(
                    "SnapTrade returned duplicate transaction identifiers. No activity was saved.",
                ));
            }
            events.push(event);
        }
        if offset == total {
            break;
        }
    }
    Ok(History(events))
}

pub(crate) fn save(
    db: &mut Connection,
    account_id: &str,
    history: History,
) -> Result<ActivityResult> {
    let transaction = db.transaction()?;
    let (_, _, jurisdiction) = crate::db::account_identity(&transaction, account_id)?
        .ok_or(crate::error::WorthweaveError::AccountNotFound)?;
    let manual: bool = transaction.query_row(
        "SELECT EXISTS (SELECT 1 FROM events WHERE account_id=?1 AND source_id NOT LIKE 'robinhood-snaptrade:%'
          UNION ALL SELECT 1 FROM robinhood_uk_statement_cash c JOIN import_batches b ON b.id=c.import_batch_id WHERE b.account_id=?1)",
        [account_id], |row| row.get(0),
    )?;
    if manual {
        return Err(error(
            "This account already uses broker files for activity. Continue importing files to avoid double-counting.",
        ));
    }
    let mut events = history.0;
    if events.is_empty() {
        return Ok(ActivityResult { events_added: 0 });
    }
    events.sort_by(|left, right| {
        (&left.occurred_at, &left.source).cmp(&(&right.occurred_at, &right.source))
    });
    let first = &events.first().expect("non-empty history").occurred_at[..10];
    let last = &events.last().expect("non-empty history").occurred_at[..10];
    // Use one batch for the connected account so repeated refreshes do not inflate import counts.
    let batch_key = crate::imports::hex(&Sha256::digest(
        format!("{SOURCE_PREFIX}{account_id}:activity").as_bytes(),
    ));
    transaction.execute(
        "INSERT INTO import_batches (id,account_id,original_filename,content_sha256,coverage_start,coverage_end)
         VALUES (?1,?2,'Robinhood activity via SnapTrade',?3,?4,?5)
         ON CONFLICT(account_id,content_sha256) DO UPDATE SET coverage_start=MIN(coverage_start,excluded.coverage_start),
            coverage_end=MAX(coverage_end,excluded.coverage_end)",
        params![Uuid::new_v4().to_string(),account_id,batch_key,first,last],
    )?;
    let batch: String = transaction.query_row(
        "SELECT id FROM import_batches WHERE account_id=?1 AND content_sha256=?2",
        params![account_id, batch_key],
        |row| row.get(0),
    )?;

    let mut added = 0;
    for event in events {
        let instrument = event
            .ticker
            .as_ref()
            .map(|ticker| format!("robinhood:{jurisdiction}:{ticker}"));
        if let Some(instrument) = &instrument {
            transaction.execute(
                "INSERT INTO instruments (id,symbol,name,asset_class) VALUES (?1,?2,?3,?4)
                 ON CONFLICT(id) DO UPDATE SET name=COALESCE(instruments.name,excluded.name),
                    asset_class=COALESCE(instruments.asset_class,excluded.asset_class)",
                params![instrument, event.ticker, event.name, event.asset_class],
            )?;
        }
        let (amount, scale) = parts(event.amount.normalize());
        let quantity = event.quantity.map(|quantity| parts(quantity.normalize()));
        let quantity_coefficient = quantity.as_ref().map(|value| &value.0);
        let quantity_scale = quantity.as_ref().map(|value| value.1);
        let inserted = transaction.execute(
            "INSERT OR IGNORE INTO events (id,account_id,import_batch_id,source_id,event_type,occurred_at,
             description,amount_coefficient,amount_scale,currency,quantity_coefficient,quantity_scale,
             native_amount_coefficient,native_amount_scale,native_currency,instrument_id)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?8,?9,?10,?13)",
            params![Uuid::new_v4().to_string(),account_id,batch,event.source,event.event_type,event.occurred_at,
               event.description,amount,scale,event.currency,quantity_coefficient,quantity_scale,instrument],
        )?;
        if inserted == 0 {
            let unchanged: bool = transaction.query_row(
                "SELECT EXISTS (SELECT 1 FROM events WHERE account_id=?1 AND source_id=?2 AND event_type=?3
                    AND occurred_at=?4 AND amount_coefficient=?5 AND amount_scale=?6 AND currency=?7
                    AND quantity_coefficient IS ?8 AND quantity_scale IS ?9 AND instrument_id IS ?10)",
                params![account_id,event.source,event.event_type,event.occurred_at,amount,scale,event.currency,quantity_coefficient,quantity_scale,instrument],
                |row| row.get(0),
            )?;
            if !unchanged {
                return Err(error(
                    "SnapTrade revised an existing transaction. No changes were saved.",
                ));
            }
        }
        added += inserted;
    }
    if added > 0 {
        crate::imports::robinhood::validate_holdings(&transaction, account_id)?;
    }
    transaction.commit()?;
    Ok(ActivityResult {
        events_added: added,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(amount: &str) -> History {
        let row = serde_json::from_value(serde_json::json!({
            "transaction_id":"activity-1", "type":"BUY", "date":"2026-12-01T15:00:00Z",
            "description":"Bought EXMP", "instrument":{"kind":"stock","raw_symbol":"EXMP","currency":"USD"},
            "priced_in":{"kind":"cash","code":"USD"}, "amount":amount, "units":"2",
        })).unwrap();
        History(vec![event(row).unwrap()])
    }

    #[test]
    fn activity_is_idempotent_and_revisions_or_mixed_sources_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = crate::db::open(&dir.path().join("portfolio.db")).unwrap();
        let account = crate::db::create_account(
            &db,
            &crate::models::CreateAccountInput {
                broker: "robinhood".into(),
                jurisdiction: "US".into(),
                account_type: "individual_brokerage".into(),
                display_name: "Robinhood".into(),
            },
        )
        .unwrap();
        assert_eq!(
            save(&mut db, &account.id, sample("-20.00"))
                .unwrap()
                .events_added,
            1
        );
        assert_eq!(
            save(&mut db, &account.id, sample("-20"))
                .unwrap()
                .events_added,
            0
        );
        assert!(save(&mut db, &account.id, sample("-25")).is_err());
        assert_eq!(
            crate::projections::holdings(&db).unwrap()[0]
                .cost_basis
                .as_deref(),
            Some("20")
        );

        let csv = dir.path().join("activity.csv");
        std::fs::write(&csv, "Activity Date,Process Date,Settle Date,Instrument,Description,Trans Code,Quantity,Price,Amount\n12/1/2026,,,EXMP,Bought EXMP,Buy,2,$10,($20)\n").unwrap();
        let error = crate::imports::import_file(&mut db, &account.id, &csv, "individual_brokerage")
            .unwrap_err();
        assert!(error.to_string().contains("duplicate"));
    }
}
