use std::{collections::HashSet, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, NaiveDate, Utc};
use reqwest::{Client, Url};
use ring::hmac;
use rusqlite::{Connection, OptionalExtension, params};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::{Result, WorthweaveError};

pub(crate) mod activity;

const BASE: &str = "https://api.snaptrade.com/api/v1";
const SERVICE: &str = "app.worthweave.robinhood-snaptrade";
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Deserialize, Serialize, PartialEq)]
pub(crate) struct Credentials {
    client_id: String,
    consumer_key: String,
}

#[derive(Deserialize, Serialize, PartialEq)]
pub(crate) struct Link {
    credentials: Credentials,
    pub(crate) external_id: Uuid,
}

#[derive(Deserialize)]
struct Listing<T> {
    results: Vec<T>,
}

#[derive(Deserialize)]
struct Provider {
    slug: String,
}

#[derive(Deserialize)]
struct Authorization {
    id: Uuid,
    brokerage: Provider,
    disabled: bool,
    #[serde(rename = "type")]
    access: String,
}

#[derive(Deserialize)]
struct Account {
    id: Uuid,
    connection_id: Uuid,
    kind: String,
    display_name: Option<String>,
    masked_account_number: Option<String>,
    raw_type: Option<String>,
    is_paper: Option<bool>,
    status: Option<String>,
    sync_status: Option<SyncStatus>,
}

#[derive(Deserialize)]
struct SyncStatus {
    transactions: Option<TransactionSyncStatus>,
}

#[derive(Deserialize)]
struct TransactionSyncStatus {
    initial_sync_completed: bool,
    last_successful_sync: Option<NaiveDate>,
}

#[derive(Serialize)]
pub(crate) struct AccountChoice {
    id: Uuid,
    label: String,
}

#[derive(Deserialize)]
struct Instrument {
    kind: String,
    raw_symbol: Option<String>,
    option_type: Option<String>,
    strike_price: Option<String>,
    expiration_date: Option<NaiveDate>,
    multiplier: Option<String>,
    underlying: Option<Box<Instrument>>,
    description: Option<String>,
    currency: Option<String>,
}

#[derive(Deserialize)]
struct ApiPosition {
    instrument: Instrument,
    units: Option<String>,
    price: Option<String>,
    cost_basis: Option<String>,
    currency: Option<String>,
    #[serde(default)]
    cash_equivalent: bool,
}

#[derive(Deserialize, Serialize)]
struct Freshness {
    as_of: DateTime<Utc>,
}

#[derive(Deserialize)]
struct ApiSnapshot {
    results: Vec<ApiPosition>,
    data_freshness: Freshness,
}

struct Position {
    identity: String,
    ticker: Option<String>,
    name: Option<String>,
    asset_class: &'static str,
    quantity: Decimal,
    price: Option<Decimal>,
    cost: Option<Decimal>,
    value: Option<Decimal>,
    currency: String,
}

pub(crate) struct Snapshot {
    as_of: DateTime<Utc>,
    positions: Vec<Position>,
    balances: Option<Balances>,
}

#[derive(Serialize)]
pub(crate) struct Status {
    pub(crate) connected: bool,
    pub(crate) as_of: Option<String>,
    balances: Option<Balances>,
}

#[derive(Deserialize, Serialize)]
struct Cash {
    currency: String,
    amount: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct Balances {
    account_id: Uuid,
    net_value: Option<Cash>,
    cash: Vec<Cash>,
    data_freshness: Freshness,
}

fn error(message: &str) -> WorthweaveError {
    WorthweaveError::BrokerSync(message.into())
}

fn signature(url: &Url, key: &str) -> String {
    let payload = serde_json::json!({
        "content": null,
        "path": url.path(),
        "query": url.query().unwrap_or_default(),
    });
    STANDARD.encode(hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes()),
        payload.to_string().as_bytes(),
    ))
}

fn http_client() -> Result<Client> {
    Client::builder()
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| error("Could not initialise SnapTrade HTTPS"))
}

async fn get<T: DeserializeOwned>(
    client: &Client,
    credentials: &Credentials,
    path: &str,
) -> Result<T> {
    if credentials.client_id.is_empty()
        || credentials.client_id.len() > 256
        || credentials.consumer_key.is_empty()
        || credentials.consumer_key.len() > 1024
    {
        return Err(error(
            "Enter a SnapTrade Personal client ID and consumer key",
        ));
    }
    let mut url =
        Url::parse(&format!("{BASE}{path}")).map_err(|_| error("Invalid SnapTrade endpoint"))?;
    url.query_pairs_mut()
        .append_pair("clientId", &credentials.client_id)
        .append_pair("timestamp", &Utc::now().timestamp().to_string());
    let signed = signature(&url, &credentials.consumer_key);
    let mut response = client
        .get(url)
        .header("Signature", signed)
        .send()
        .await
        .map_err(|_| error("SnapTrade could not be reached"))?;
    if !response.status().is_success() {
        return Err(match response.status().as_u16() {
            401 | 403 => {
                error("SnapTrade denied access. Check that your Personal API key is active.")
            }
            429 => error("SnapTrade is rate limiting requests. Try again later."),
            _ => error("SnapTrade could not return account data"),
        });
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| error("SnapTrade response was interrupted"))?
    {
        if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err(error("SnapTrade response exceeds the import limit"));
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| error("SnapTrade returned an unsupported response"))
}

async fn available(client: &Client, credentials: &Credentials) -> Result<Vec<Account>> {
    let connections: Vec<Authorization> = get(client, credentials, "/authorizations").await?;
    let permitted: HashSet<_> = connections
        .into_iter()
        .filter(|connection| {
            connection.brokerage.slug == "ROBINHOOD"
                && !connection.disabled
                && connection.access == "read"
        })
        .map(|connection| connection.id)
        .collect();
    let accounts: Listing<Account> = get(client, credentials, "/accounts/all").await?;
    Ok(accounts
        .results
        .into_iter()
        .filter(|account| {
            account.kind == "investment"
                && permitted.contains(&account.connection_id)
                && account.is_paper != Some(true)
                && !matches!(account.status.as_deref(), Some("unavailable" | "archived"))
        })
        .collect())
}

pub(crate) async fn discover(credentials: Credentials) -> Result<Vec<AccountChoice>> {
    Ok(available(&http_client()?, &credentials)
        .await?
        .into_iter()
        .map(|account| {
            let details = [
                account.display_name.as_deref().unwrap_or("Robinhood"),
                account.raw_type.as_deref().unwrap_or_default(),
                account.masked_account_number.as_deref().unwrap_or_default(),
            ];
            AccountChoice {
                id: account.id,
                label: details
                    .into_iter()
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
            }
        })
        .collect())
}

fn decimal(value: Option<String>) -> Result<Option<Decimal>> {
    value
        .map(|value| {
            Decimal::from_str_exact(&value)
                .map_err(|_| error("SnapTrade returned an invalid decimal"))
        })
        .transpose()
}

fn valid_symbol(symbol: Option<String>) -> Result<String> {
    symbol
        .filter(|ticker| {
            !ticker.is_empty()
                && ticker.len() <= 12
                && ticker.bytes().all(|byte| {
                    byte.is_ascii_uppercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'.' | b'-')
                })
        })
        .ok_or_else(|| error("SnapTrade returned an invalid ticker"))
}

fn parse_positions(snapshot: ApiSnapshot) -> Result<Snapshot> {
    let mut identities = HashSet::new();
    let mut positions = Vec::new();
    for position in snapshot.results {
        let instrument = position.instrument;
        let kind = instrument.kind.as_str();
        if kind == "cash" || position.cash_equivalent {
            continue;
        }
        let contract_error = || error("SnapTrade did not provide a supported option contract");
        let (asset_class, identity, ticker, multiplier, fallback_currency) = match kind {
            "option" => {
                let underlying = instrument.underlying.ok_or_else(contract_error)?;
                let symbol = valid_symbol(underlying.raw_symbol)?;
                let date = instrument.expiration_date.ok_or_else(contract_error)?;
                let right = match instrument.option_type.as_deref() {
                    Some("CALL") => "C",
                    Some("PUT") => "P",
                    _ => return Err(contract_error()),
                };
                let strike = decimal(instrument.strike_price)?
                    .filter(|strike| *strike > Decimal::ZERO)
                    .ok_or_else(contract_error)?;
                let multiplier = decimal(instrument.multiplier)?
                    .filter(|units| *units == Decimal::from(100))
                    .ok_or_else(contract_error)?;
                (
                    "Option",
                    format!(
                        "option:{symbol}:{}:{right}:{}",
                        date.format("%Y%m%d"),
                        strike.normalize()
                    ),
                    None,
                    multiplier,
                    underlying.currency,
                )
            }
            "stock" | "preferred_stock" | "adr" | "etf" => {
                let ticker = valid_symbol(instrument.raw_symbol)?;
                (
                    if kind == "etf" { "ETF" } else { "STK" },
                    ticker.clone(),
                    Some(ticker),
                    Decimal::ONE,
                    instrument.currency,
                )
            }
            _ => {
                return Err(error(
                    "This Robinhood account holds an instrument type that positions sync cannot value",
                ));
            }
        };
        if !identities.insert(identity.clone()) {
            return Err(error(
                "SnapTrade returned duplicate positions for the same instrument",
            ));
        }
        let currency = position
            .currency
            .or(fallback_currency)
            .filter(|currency| matches!(currency.as_str(), "USD" | "GBP"))
            .ok_or_else(|| error("SnapTrade did not provide a supported position currency"))?;
        let quantity = decimal(position.units)?
            .ok_or_else(|| error("SnapTrade did not provide a position quantity"))?;
        if kind == "option" && !quantity.fract().is_zero() {
            return Err(contract_error());
        }
        let per_contract = |value: Option<Decimal>| {
            value
                .map(|amount| {
                    amount
                        .checked_mul(multiplier)
                        .filter(|value| *value >= Decimal::ZERO)
                        .ok_or_else(|| {
                            error("SnapTrade returned an invalid position price or cost")
                        })
                })
                .transpose()
        };
        let price = per_contract(decimal(position.price)?)?;
        let cost_per_unit = per_contract(decimal(position.cost_basis)?)?;
        let scale_value = |value: Option<Decimal>| {
            value
                .map(|amount| {
                    amount.checked_mul(quantity).ok_or_else(|| {
                        error("SnapTrade position exceeds the supported value range")
                    })
                })
                .transpose()
        };
        positions.push(Position {
            identity,
            ticker,
            name: instrument.description,
            asset_class,
            quantity,
            price,
            cost: scale_value(cost_per_unit)?,
            value: scale_value(price)?,
            currency,
        });
    }
    Ok(Snapshot {
        as_of: snapshot.data_freshness.as_of,
        positions,
        balances: None,
    })
}

pub(crate) async fn fetch(link: &Link) -> Result<Snapshot> {
    let client = http_client()?;
    if !available(&client, &link.credentials)
        .await?
        .iter()
        .any(|account| account.id == link.external_id)
    {
        return Err(error(
            "Select an active read-only Robinhood account in SnapTrade",
        ));
    }
    let positions_path = format!("/accounts/{}/positions/all", link.external_id);
    let balances_path = format!("/accounts/{}/balances/v2", link.external_id);
    let (positions, balances): (ApiSnapshot, Balances) = futures_util::try_join!(
        get(&client, &link.credentials, &positions_path),
        get(&client, &link.credentials, &balances_path),
    )?;
    if balances.account_id != link.external_id {
        return Err(error("SnapTrade returned balances for a different account"));
    }
    for cash in balances.cash.iter().chain(balances.net_value.iter()) {
        if cash.currency.len() != 3 || !cash.currency.bytes().all(|byte| byte.is_ascii_uppercase())
        {
            return Err(error("SnapTrade returned an invalid balance currency"));
        }
        decimal(cash.amount.clone())?;
    }
    let mut snapshot = parse_positions(positions)?;
    snapshot.balances = Some(balances);
    Ok(snapshot)
}

fn entry(account_id: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, account_id).map_err(|_| error("macOS Keychain is unavailable"))
}

pub(crate) fn load(account_id: &str) -> Result<Option<Link>> {
    match entry(account_id)?.get_password() {
        Ok(value) => serde_json::from_str(&value)
            .map(Some)
            .map_err(|_| error("Reconnect the Robinhood account in Settings")),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(error(
            "Could not read the SnapTrade connection from macOS Keychain",
        )),
    }
}

pub(crate) fn store(account_id: &str, link: &Link) -> Result<()> {
    let value = serde_json::to_string(link)
        .map_err(|_| error("Could not encode the SnapTrade connection"))?;
    entry(account_id)?
        .set_password(&value)
        .map_err(|_| error("Could not save the SnapTrade connection in macOS Keychain"))
}

pub(crate) fn remove(account_id: &str) -> Result<()> {
    match entry(account_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(error(
            "Could not remove the SnapTrade connection from macOS Keychain",
        )),
    }
}

fn parts(value: Decimal) -> (String, u32) {
    (value.mantissa().to_string(), value.scale())
}

pub(crate) fn validate_destination(connection: &Connection, id: &str) -> Result<()> {
    match crate::db::account_identity(connection, id)? {
        Some((broker, account_type, jurisdiction)) if broker == "robinhood" => {
            if jurisdiction == "GB" && account_type == "stocks_and_shares_isa" {
                return Err(error("SnapTrade does not support Robinhood UK ISAs"));
            }
            Ok(())
        }
        _ => Err(error("Choose a Robinhood destination account")),
    }
}

pub(crate) fn status(connection: &Connection, account_id: &str) -> Result<Status> {
    validate_destination(connection, account_id)?;
    let as_of = connection.query_row(
        "SELECT last_success_at FROM broker_connections WHERE provider='robinhood_snaptrade' AND account_id=?1",
        [account_id], |row| row.get::<_, Option<String>>(0),
    ).optional()?.flatten();
    let balances: Option<String> = connection
        .query_row(
            "SELECT balances FROM robinhood_sync_balances WHERE account_id=?1",
            [account_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(Status {
        connected: load(account_id)?.is_some(),
        as_of,
        balances: balances
            .map(|data| serde_json::from_str(&data))
            .transpose()
            .map_err(|_| error("Could not read the saved Robinhood balances"))?,
    })
}

pub(crate) fn save(
    connection: &mut Connection,
    account_id: &str,
    link: &Link,
    snapshot: Snapshot,
) -> Result<Status> {
    let transaction = connection.transaction()?;
    let (broker, _, jurisdiction) = crate::db::account_identity(&transaction, account_id)?
        .ok_or(WorthweaveError::AccountNotFound)?;
    if broker != "robinhood" {
        return Err(error("Choose a Robinhood destination account"));
    }
    let external = link.external_id.to_string();
    if transaction.query_row(
        "SELECT EXISTS (SELECT 1 FROM broker_connections WHERE provider='robinhood_snaptrade' AND account_id<>?1 AND external_account_id=?2)",
        params![account_id, external], |row| row.get::<_, bool>(0),
    )? {
        return Err(error("This SnapTrade account is already linked to another Worthweave account"));
    }
    let previous: Option<(Option<String>, Option<String>)> = transaction.query_row(
        "SELECT external_account_id, last_success_at FROM broker_connections WHERE account_id=?1 AND provider='robinhood_snaptrade'",
        [account_id], |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional()?;
    if let Some((Some(previous_id), previous_date)) = previous {
        if previous_id != external {
            return Err(error(
                "Use a separate Worthweave account for a different Robinhood account",
            ));
        }
        if previous_date
            .as_deref()
            .and_then(|date| DateTime::parse_from_rfc3339(date).ok())
            .is_some_and(|date| date > snapshot.as_of)
        {
            return Err(error(
                "SnapTrade returned positions older than the last saved snapshot",
            ));
        }
    }
    let date = snapshot.as_of.date_naive().to_string();
    let has_statement: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM robinhood_uk_statement_cash c JOIN import_batches b ON b.id=c.import_batch_id WHERE b.account_id=?1 AND b.coverage_end=?2)",
        params![account_id, date], |row| row.get(0),
    )?;
    if has_statement {
        return Err(error(
            "A UK statement already supplied positions for this date",
        ));
    }
    let as_of = snapshot.as_of.to_rfc3339();
    let digest = crate::imports::hex(&Sha256::digest(
        format!("snaptrade:{external}:{date}").as_bytes(),
    ));
    transaction.execute(
        "INSERT OR IGNORE INTO import_batches (id,account_id,original_filename,content_sha256,coverage_start,coverage_end)
         VALUES (?1,?2,'Robinhood positions via SnapTrade',?3,?4,?4)",
        params![Uuid::new_v4().to_string(), account_id, digest, date],
    )?;
    let batch: String = transaction.query_row(
        "SELECT id FROM import_batches WHERE account_id=?1 AND content_sha256=?2",
        params![account_id, digest],
        |row| row.get(0),
    )?;
    transaction.execute("DELETE FROM broker_position_snapshots WHERE account_id=?1 AND report_date=?2 AND import_batch_id=?3", params![account_id,date,batch])?;
    for position in snapshot.positions {
        let id = format!("robinhood:{jurisdiction}:{}", position.identity);
        transaction.execute(
            "INSERT INTO instruments (id,symbol,name,asset_class) VALUES (?1,?2,?3,?4)
             ON CONFLICT(id) DO UPDATE SET name=COALESCE(instruments.name,excluded.name),asset_class=COALESCE(instruments.asset_class,excluded.asset_class)",
            params![id,position.ticker,position.name,position.asset_class],
        )?;
        if let Some(price) = position.price {
            let (coefficient, scale) = parts(price);
            transaction.execute(
                "INSERT INTO market_prices (instrument_id,price_coefficient,price_scale,currency,as_of,source)
                 VALUES (?1,?2,?3,?4,?5,'robinhood_snaptrade')
                 ON CONFLICT(instrument_id) DO UPDATE SET price_coefficient=excluded.price_coefficient,
                   price_scale=excluded.price_scale,currency=excluded.currency,as_of=excluded.as_of,source=excluded.source
                 WHERE market_prices.as_of<=excluded.as_of AND market_prices.source<>'manual'",
                params![id,coefficient,scale,position.currency,as_of],
            )?;
        }
        let (quantity, quantity_scale) = parts(position.quantity);
        let cost = position.cost.map(parts);
        let value = position.value.map(parts);
        transaction.execute(
            "INSERT INTO broker_position_snapshots (id,account_id,import_batch_id,report_date,instrument_id,
               quantity_coefficient,quantity_scale,cost_basis_coefficient,cost_basis_scale,cost_basis_currency,
               position_value_coefficient,position_value_scale,position_value_currency)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?10)",
            params![Uuid::new_v4().to_string(),account_id,batch,date,id,quantity,quantity_scale,
               cost.as_ref().map(|v| &v.0),cost.as_ref().map(|v| v.1),position.currency,
               value.as_ref().map(|v| &v.0),value.as_ref().map(|v| v.1)],
        )?;
    }
    // A zero row makes an empty snapshot authoritative for previously held instruments.
    let marker = format!("robinhood:snapshot:{account_id}");
    transaction.execute(
        "INSERT OR IGNORE INTO instruments (id) VALUES (?1)",
        [&marker],
    )?;
    transaction.execute(
        "INSERT INTO broker_position_snapshots (id,account_id,import_batch_id,report_date,instrument_id,quantity_coefficient,quantity_scale)
         VALUES (?1,?2,?3,?4,?5,'0',0)",
        params![Uuid::new_v4().to_string(),account_id,batch,date,marker],
    )?;
    transaction.execute(
        "INSERT INTO broker_connections (account_id,provider,environment,external_account_id,last_success_at)
         VALUES (?1,'robinhood_snaptrade','live',?2,?3)
         ON CONFLICT(account_id) DO UPDATE SET external_account_id=excluded.external_account_id,last_success_at=excluded.last_success_at",
        params![account_id,external,as_of],
    )?;
    if let Some(balances) = &snapshot.balances {
        let json = serde_json::to_string(balances)
            .map_err(|_| error("Could not encode the Robinhood balances"))?;
        transaction.execute(
            "INSERT INTO robinhood_sync_balances (account_id,balances) VALUES (?1,?2)
             ON CONFLICT(account_id) DO UPDATE SET balances=excluded.balances",
            params![account_id, json],
        )?;
    }
    transaction.commit()?;
    Ok(Status {
        connected: true,
        as_of: Some(as_of),
        balances: snapshot.balances,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_the_exact_encoded_query() {
        let url = Url::parse("https://api.snaptrade.com/api/v1/accounts/all?clientId=example%2Blocal&timestamp=1715123456").unwrap();
        assert_eq!(
            signature(&url, "test-secret"),
            "rF5w7u4/kV3drNU7eiU1kdRK9Gosr9rljBEdEIkaqo0="
        );
    }

    #[test]
    fn snapshots_scale_options_and_authoritatively_clear_empty_accounts() {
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
        let link = Link {
            credentials: Credentials {
                client_id: "test".into(),
                consumer_key: "test".into(),
            },
            external_id: Uuid::new_v4(),
        };
        let payload = serde_json::json!({
            "results": [{
                "instrument": {"kind":"option", "description":"Sample put", "option_type":"PUT",
                    "strike_price":"25", "expiration_date":"2026-12-18", "multiplier":"100",
                    "underlying":{"kind":"stock","raw_symbol":"SAMP","currency":"USD"}
                },
                "units":"-2", "price":"0.75", "cost_basis":"1.25", "currency":"USD"
            }],
            "data_freshness":{"as_of":"2026-12-01T15:00:00Z"}
        });
        let snapshot = parse_positions(serde_json::from_value(payload).unwrap()).unwrap();
        assert_eq!(snapshot.positions[0].cost, Some(Decimal::from(-250)));
        assert_eq!(snapshot.positions[0].value, Some(Decimal::from(-150)));
        save(&mut db, &account.id, &link, snapshot).unwrap();
        let holdings = crate::projections::holdings(&db).unwrap();
        assert_eq!(
            holdings[0].instrument_id,
            "robinhood:US:option:SAMP:20261218:P:25"
        );
        assert_eq!(holdings[0].quantity, "-2");

        let empty = parse_positions(
            serde_json::from_value(serde_json::json!({
                "results": [], "data_freshness":{"as_of":"2026-12-01T17:00:00Z"}
            }))
            .unwrap(),
        )
        .unwrap();
        save(&mut db, &account.id, &link, empty).unwrap();
        assert!(crate::projections::holdings(&db).unwrap().is_empty());
        let stale = parse_positions(
            serde_json::from_value(serde_json::json!({
                "results": [], "data_freshness":{"as_of":"2026-12-01T16:00:00Z"}
            }))
            .unwrap(),
        )
        .unwrap();
        assert!(save(&mut db, &account.id, &link, stale).is_err());
    }
}
