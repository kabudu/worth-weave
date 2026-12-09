use std::collections::HashMap;

use chrono::NaiveDate;
use rusqlite::{Connection, params};
use rust_decimal::Decimal;

use super::{Event, MAX_IMPORT_ROWS, ParsedImport, exact_value, stable_id};
use crate::error::{Result, WorthweaveError};

const HEADERS: [&str; 9] = [
    "Activity Date",
    "Process Date",
    "Settle Date",
    "Instrument",
    "Description",
    "Trans Code",
    "Quantity",
    "Price",
    "Amount",
];

fn usd(raw: &str) -> Option<Decimal> {
    let (raw, negative) = if let Some(raw) = raw
        .strip_prefix('(')
        .and_then(|value| value.strip_suffix(')'))
    {
        (raw, true)
    } else if let Some(raw) = raw.strip_prefix('-') {
        (raw, true)
    } else {
        (raw, false)
    };
    let digits = raw.strip_prefix('$')?;
    if digits.contains(',') {
        let integer = digits.split('.').next()?;
        let mut groups = integer.split(',');
        if !matches!(groups.next()?.len(), 1..=3)
            || groups.any(|group| group.len() != 3)
            || digits
                .split_once('.')
                .is_some_and(|(_, fraction)| fraction.contains(','))
        {
            return None;
        }
    }
    if !digits
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b','))
    {
        return None;
    }
    let value = Decimal::from_str_exact(&digits.replace(',', "")).ok()?;
    Some(if negative { -value } else { value })
}

pub(crate) fn split_ratio(description: &str) -> Option<(i64, i64)> {
    let words = description.split_whitespace().collect::<Vec<_>>();
    let start = words
        .iter()
        .position(|word| word.trim_end_matches(':').eq_ignore_ascii_case("split"))?
        + 1;
    let suffix = &words[start..];
    let (numerator, denominator) = if let [left, connector, right, ..] = suffix
        && matches!(connector.to_ascii_lowercase().as_str(), "for" | "to" | ":")
    {
        (*left, *right)
    } else {
        let ratio = suffix.first()?;
        ratio
            .split_once(':')
            .or_else(|| ratio.split_once("-for-"))?
    };
    let numerator = numerator.parse::<i64>().ok()?;
    let denominator = denominator
        .trim_end_matches(['.', ',', ';'])
        .parse::<i64>()
        .ok()?;
    if !(1..=1_000_000).contains(&numerator) || !(1..=1_000_000).contains(&denominator) {
        return None;
    }
    let divisor = super::gcd(numerator as u64, denominator as u64) as i64;
    Some((numerator / divisor, denominator / divisor))
}

fn option_contract(symbol: &str, description: &str) -> Option<(String, String, bool, Decimal)> {
    let words = description.split_whitespace().collect::<Vec<_>>();
    for part in words.windows(4).filter(|part| part[0] == symbol) {
        let Ok(expiration) = NaiveDate::parse_from_str(part[1], "%m/%d/%Y") else {
            continue;
        };
        let right = match part[2] {
            "Call" => "C",
            "Put" => "P",
            _ => continue,
        };
        let Some(strike) = usd(part[3]).filter(|value| *value > Decimal::ZERO) else {
            continue;
        };
        let short_date = expiration.format("%Y%m%d");
        let label = format!(
            "{symbol} {} {} ${}",
            expiration.format("%d %b %Y"),
            part[2],
            strike.normalize()
        );
        return Some((
            format!(
                "robinhood:US:option:{symbol}:{short_date}:{right}:{}",
                strike.normalize()
            ),
            label,
            right == "C",
            strike,
        ));
    }
    None
}

pub(super) fn parse(content: &[u8]) -> Result<ParsedImport> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(content);
    let headers = reader
        .headers()
        .map_err(|_| WorthweaveError::UnsupportedBrokerImport)?;
    if !headers.iter().eq(HEADERS) {
        return Err(WorthweaveError::UnsupportedBrokerImport);
    }

    let mut start = NaiveDate::MAX;
    let mut end = NaiveDate::MIN;
    let mut events = Vec::new();
    let mut occurrences = HashMap::<String, usize>::new();
    let mut delivered = Vec::new();
    let mut settled = Vec::new();
    let mut footer = false;
    for (index, record) in reader.records().enumerate() {
        if index >= MAX_IMPORT_ROWS {
            return Err(WorthweaveError::ImportRowLimit);
        }
        let row_number = index + 2;
        let invalid =
            |reason: &str| WorthweaveError::Csv(format!("Robinhood row {row_number}: {reason}"));
        let row = record.map_err(|_| invalid("cannot read CSV record"))?;
        if row.iter().all(str::is_empty) {
            continue;
        }
        let padded_footer =
            row.len() == HEADERS.len() + 1 && row.iter().take(HEADERS.len()).all(str::is_empty);
        if padded_footer
            || row.iter().filter(|field| !field.is_empty()).count() == 1
                && row.iter().any(|field| {
                    field.starts_with("The data provided is for informational purposes only")
                })
        {
            footer = true;
            continue;
        }
        if footer || row.len() != HEADERS.len() {
            return Err(invalid("unexpected row layout"));
        }
        let date = NaiveDate::parse_from_str(&row[0], "%m/%d/%Y")
            .map_err(|_| invalid("invalid activity date"))?;
        let symbol = &row[3];
        if !symbol.is_empty()
            && (symbol.len() > 12
                || !symbol.bytes().all(|byte| {
                    byte.is_ascii_uppercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'.' | b'-')
                }))
        {
            return Err(invalid("expected a stock or ETF ticker"));
        }
        let code = &row[5];
        let description = &row[4];
        let option = match code {
            "BTO" | "STC" | "STO" | "BTC" | "OEXP" | "OEXCS" | "OASGN" => Some(
                option_contract(symbol, description)
                    .ok_or_else(|| invalid("unrecognised option contract"))?,
            ),
            _ => None,
        };
        if matches!(code, "SPL" | "SPR") {
            let (numerator, denominator) = split_ratio(description)
                .filter(|_| {
                    !symbol.is_empty()
                        && row[7].is_empty()
                        && (row[8].is_empty()
                            || usd(&row[8]).is_some_and(|amount| amount.is_zero()))
                })
                .ok_or_else(|| invalid("stock split needs an explicit ratio and no cash leg"))?;
            start = start.min(date);
            end = end.max(date);
            events.push(Event {
                source_id: format!("robinhood-us:split:{symbol}:{date}:{numerator}:{denominator}"),
                event_type: "split",
                occurred_at: format!("{date}T00:00:00"),
                description: format!("Stock split {numerator} for {denominator}"),
                amount: None,
                currency: Some("USD".into()),
                quantity: None,
                native_amount: None,
                native_currency: None,
                broker_fx_rate: None,
                instrument_id: Some(format!("robinhood:US:{symbol}")),
                symbol: Some(symbol.into()),
                name: None,
                asset_class: None,
            });
            continue;
        }
        let share_delivery = if matches!(code, "Buy" | "Sell") {
            let description = description.to_ascii_lowercase();
            if description.contains("option assigned") {
                Some("option_assignment")
            } else if description.contains("option exercised") {
                Some("option_exercise")
            } else {
                None
            }
        } else {
            None
        };
        let event_type = match code {
            "Buy" | "BTO" => "buy",
            "Sell" | "STC" => "sell",
            "STO" => "option_short_open",
            "BTC" => "option_short_close",
            "OEXP" => "option_expire",
            "OEXCS" => "option_exercise",
            "OASGN" => "option_assignment",
            "CDIV" => "dividend",
            "INT" => "interest",
            "GMPC" | "GOLD" | "DFEE" | "AFEE" => "fee",
            "DTAX" => "tax",
            "ACH" => "cash",
            code if code.len() <= 12
                && !code.is_empty()
                && code.bytes().all(|byte| byte.is_ascii_alphanumeric()) =>
            {
                return Err(invalid(&format!(
                    "unsupported transaction code {code}; no rows from this file were imported"
                )));
            }
            _ => {
                return Err(invalid(
                    "unsupported transaction code; no rows from this file were imported",
                ));
            }
        };
        let no_cash = matches!(code, "OEXP" | "OEXCS" | "OASGN");
        let amount = if no_cash
            && (row[8].is_empty() || usd(&row[8]).is_some_and(|value| value.is_zero()))
        {
            Decimal::ZERO
        } else {
            usd(&row[8])
                .filter(|value| !value.is_zero() && !no_cash)
                .ok_or_else(|| invalid("unexpected USD cash amount"))?
        };
        let event_type = match (event_type, amount.is_sign_negative()) {
            ("cash", false) => "deposit",
            ("cash", true) => "withdrawal",
            ("buy" | "fee" | "tax" | "option_short_close", false)
            | ("sell" | "dividend" | "interest" | "option_short_open", true) => {
                return Err(invalid(
                    "cash amount has the wrong sign for this transaction",
                ));
            }
            (event_type, _) => event_type,
        };
        let quantity = if matches!(
            event_type,
            "buy"
                | "sell"
                | "option_short_open"
                | "option_short_close"
                | "option_expire"
                | "option_exercise"
                | "option_assignment"
        ) {
            if symbol.is_empty()
                || (!no_cash && !usd(&row[7]).is_some_and(|price| price > Decimal::ZERO))
            {
                return Err(invalid(
                    "trade requires a ticker and a positive USD execution price",
                ));
            }
            let raw_quantity = &row[6];
            let raw_quantity = if event_type == "sell" || option.is_some() {
                raw_quantity.strip_suffix('S').unwrap_or(raw_quantity)
            } else {
                raw_quantity
            };
            let quantity = Decimal::from_str_exact(raw_quantity)
                .ok()
                .filter(|quantity| {
                    *quantity > Decimal::ZERO && (option.is_none() || quantity.fract().is_zero())
                })
                .ok_or_else(|| invalid("trade requires a positive share quantity"))?;
            Some(exact_value(quantity, None))
        } else {
            if !row[6].is_empty() || !row[7].is_empty() {
                return Err(invalid("cash entry unexpectedly changes a position"));
            }
            None
        };

        let fingerprint = stable_id("robinhood-us", &row);
        // Reports are date-bounded and omit execution IDs. Preserve identical fills
        // within a report and match the same multiplicity in overlapping reports.
        let occurrence = occurrences.entry(fingerprint.clone()).or_default();
        *occurrence += 1;
        let index = events.len();
        if let Some(kind) = share_delivery {
            delivered.push((index, kind, usd(&row[7])));
        }
        if matches!(event_type, "option_exercise" | "option_assignment")
            && let Some((_, _, is_call, strike)) = option.as_ref()
        {
            settled.push((index, *is_call, *strike));
        }
        let amount = exact_value(amount, Some(2));
        start = start.min(date);
        end = end.max(date);
        events.push(Event {
            source_id: format!("{fingerprint}:{occurrence}"),
            event_type,
            occurred_at: format!("{date}T00:00:00"),
            description: description.into(),
            amount: Some(amount.clone()),
            currency: Some("USD".into()),
            quantity,
            native_amount: Some(amount),
            native_currency: Some("USD".into()),
            broker_fx_rate: None,
            instrument_id: option
                .as_ref()
                .map(|(id, ..)| id.clone())
                .or_else(|| (!symbol.is_empty()).then(|| format!("robinhood:US:{symbol}"))),
            symbol: if option.is_some() {
                None
            } else {
                (!symbol.is_empty()).then(|| symbol.into())
            },
            name: option
                .as_ref()
                .map(|(_, label, ..)| label.clone())
                .or_else(|| {
                    (matches!(event_type, "buy" | "sell") && !description.is_empty())
                        .then(|| {
                            description
                                .split("CUSIP:")
                                .next()
                                .unwrap_or(description)
                                .trim()
                                .to_owned()
                        })
                        .filter(|name| !name.is_empty())
                }),
            asset_class: option.map(|_| "Option".into()),
        });
    }
    if events.is_empty() {
        return Err(WorthweaveError::Csv(
            "Robinhood report contains no activity rows".into(),
        ));
    }
    let option_settlements = pair_deliveries(&events, &settled, &delivered)?;
    Ok(ParsedImport {
        start,
        end,
        events,
        warnings: vec!["Robinhood activity reports contain trade history but no current positions or quotes. Import your full history for holdings and use market data for current values.".into()],
        positions: Vec::new(),
        option_settlements,
    })
}

pub(super) struct Settlement {
    option: usize,
    shares: usize,
}

fn exact_decimal(value: &super::ExactValue) -> Option<Decimal> {
    Decimal::try_from_i128_with_scale(value.coefficient.parse().ok()?, value.scale).ok()
}

fn pair_deliveries(
    events: &[Event],
    settled: &[(usize, bool, Decimal)],
    delivered: &[(usize, &str, Option<Decimal>)],
) -> Result<Vec<Settlement>> {
    let mismatch = || {
        WorthweaveError::Csv(
        "Robinhood option exercise or assignment requires a unique matching 100-share delivery at the strike price".into(),
    )
    };
    let mut shares_by_key = HashMap::new();
    for &(index, kind, strike) in delivered {
        let event = &events[index];
        let key = (
            event.occurred_at.as_str(),
            event.symbol.as_deref().ok_or_else(mismatch)?,
            kind,
            event.event_type,
            event
                .quantity
                .as_ref()
                .and_then(exact_decimal)
                .ok_or_else(mismatch)?,
            strike.ok_or_else(mismatch)?,
        );
        if shares_by_key.insert(key, index).is_some() {
            return Err(mismatch());
        }
    }
    let mut pairs = Vec::new();
    for &(index, is_call, strike) in settled {
        let event = &events[index];
        let exercise = event.event_type == "option_exercise";
        let stock_side = if exercise == is_call { "buy" } else { "sell" };
        let ticker = event
            .instrument_id
            .as_deref()
            .and_then(|id| id.split(':').nth(3))
            .ok_or_else(mismatch)?;
        let shares = event
            .quantity
            .as_ref()
            .and_then(exact_decimal)
            .and_then(|contracts| contracts.checked_mul(Decimal::from(100)))
            .ok_or_else(mismatch)?;
        let key = (
            event.occurred_at.as_str(),
            ticker,
            event.event_type,
            stock_side,
            shares,
            strike,
        );
        let shares = shares_by_key.remove(&key).ok_or_else(mismatch)?;
        pairs.push(Settlement {
            option: index,
            shares,
        });
    }
    if !shares_by_key.is_empty() {
        return Err(mismatch());
    }
    pairs.sort_by_key(|pair| &events[pair.option].occurred_at);
    Ok(pairs)
}

fn premium_error() -> WorthweaveError {
    WorthweaveError::Csv(
        "Robinhood option settlement needs complete opening premium history".into(),
    )
}

pub(super) fn adjust_settlements(
    db: &Connection,
    account_id: &str,
    events: &mut [Event],
    settlements: &[Settlement],
) -> Result<()> {
    let mut present =
        db.prepare("SELECT EXISTS(SELECT 1 FROM events WHERE account_id=?1 AND source_id=?2)")?;
    let mut later_settlement = db.prepare(
        "SELECT EXISTS(SELECT 1 FROM events WHERE account_id=?1 AND instrument_id=?2 AND occurred_at>=?3
         AND event_type IN ('option_assignment','option_exercise'))",
    )?;
    let mut new_options: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, event) in events.iter().enumerate() {
        if event.asset_class.as_deref() != Some("Option")
            || present.query_row(params![account_id, event.source_id], |row| {
                row.get::<_, bool>(0)
            })?
        {
            continue;
        }
        let id = event.instrument_id.as_ref().ok_or_else(premium_error)?;
        if later_settlement.query_row(params![account_id, id, event.occurred_at], |row| {
            row.get::<_, bool>(0)
        })? {
            return Err(WorthweaveError::Csv(
                "Import earlier Robinhood option fills before importing the settlement that uses them".into(),
            ));
        }
        new_options.entry(id.clone()).or_default().push(index);
    }
    if settlements.is_empty() {
        return Ok(());
    }
    let mut history = db.prepare(
        "SELECT occurred_at,event_type,quantity_coefficient,quantity_scale,amount_coefficient,amount_scale
         FROM events WHERE account_id=?1 AND instrument_id=?2 AND occurred_at<?3",
    )?;
    for pair in settlements {
        let option = &events[pair.option];
        let shares = &events[pair.shares];
        let known_option = present.query_row(params![account_id, option.source_id], |row| {
            row.get::<_, bool>(0)
        })?;
        let known_shares = present.query_row(params![account_id, shares.source_id], |row| {
            row.get::<_, bool>(0)
        })?;
        if known_option && known_shares {
            continue;
        }
        if known_option || known_shares {
            return Err(premium_error());
        }
        let instrument = option.instrument_id.as_ref().ok_or_else(premium_error)?;
        let contract_count = option
            .quantity
            .as_ref()
            .and_then(exact_decimal)
            .ok_or_else(premium_error)?;
        let mut prior = history.query(params![account_id, instrument, option.occurred_at])?;
        let mut trades = Vec::new();
        while let Some(row) = prior.next()? {
            let decode = |index| -> Result<Decimal> {
                let coefficient: String = row.get(index)?;
                let scale: u32 = row.get(index + 1)?;
                exact_decimal(&super::ExactValue { coefficient, scale }).ok_or_else(premium_error)
            };
            trades.push((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                decode(2)?,
                decode(4)?.abs(),
            ));
        }
        for &index in new_options.get(instrument).into_iter().flatten() {
            let earlier = &events[index];
            if earlier.occurred_at < option.occurred_at {
                trades.push((
                    earlier.occurred_at.clone(),
                    earlier.event_type.into(),
                    earlier
                        .quantity
                        .as_ref()
                        .and_then(exact_decimal)
                        .ok_or_else(premium_error)?,
                    earlier
                        .amount
                        .as_ref()
                        .and_then(exact_decimal)
                        .ok_or_else(premium_error)?
                        .abs(),
                ));
            }
        }
        trades.sort_by(|left, right| left.0.cmp(&right.0));
        let mut quantity = Decimal::ZERO;
        let mut basis = Decimal::ZERO;
        for (_, side, contracts, amount) in trades {
            if matches!(side.as_str(), "buy" | "option_short_open") {
                quantity = quantity.checked_add(contracts).ok_or_else(premium_error)?;
                basis = basis.checked_add(amount).ok_or_else(premium_error)?;
            } else {
                if contracts > quantity || quantity.is_zero() {
                    return Err(premium_error());
                }
                basis -= basis / quantity * contracts;
                quantity -= contracts;
            }
        }
        if quantity < contract_count {
            return Err(premium_error());
        }
        let premium = basis / quantity * contract_count;
        let cash = shares
            .native_amount
            .as_ref()
            .and_then(exact_decimal)
            .ok_or_else(premium_error)?;
        let adjusted = if option.event_type == "option_exercise" {
            cash.checked_sub(premium)
        } else {
            cash.checked_add(premium)
        }
        .filter(|adjusted| {
            adjusted.is_zero() || adjusted.is_sign_negative() == cash.is_sign_negative()
        })
        .ok_or_else(premium_error)?;
        events[pair.option].amount = Some(exact_value(premium, Some(2)));
        events[pair.shares].amount = Some(exact_value(adjusted, Some(2)));
    }
    Ok(())
}

// Check the candidate ledger after deduplication, inside the import transaction.
pub(crate) fn validate_holdings(connection: &Connection, account_id: &str) -> Result<()> {
    let mut query = connection.prepare(
        "SELECT instrument_id, occurred_at, event_type, quantity_coefficient, quantity_scale, description
         FROM events
         WHERE account_id=?1 AND event_type IN ('buy', 'sell', 'split', 'option_short_open', 'option_short_close', 'option_expire', 'option_exercise', 'option_assignment')
         ORDER BY instrument_id, occurred_at, CASE event_type WHEN 'split' THEN 0 WHEN 'buy' THEN 1 ELSE 2 END",
    )?;
    let mut rows = query.query([account_id])?;
    let mut holding = String::new();
    let mut previous_date = String::new();
    let mut previous_side = String::new();
    let mut balance = Decimal::ZERO;
    while let Some(row) = rows.next()? {
        let instrument: String = row.get(0)?;
        let date: String = row.get(1)?;
        let side: String = row.get(2)?;
        if holding != instrument {
            holding = instrument;
            balance = Decimal::ZERO;
            previous_date.clear();
        }
        if side == "split" {
            if previous_date == date && previous_side == "split" {
                return Err(WorthweaveError::Csv(
                    "conflicting Robinhood splits on the same date".into(),
                ));
            }
            let description: String = row.get(5)?;
            let (numerator, denominator) = split_ratio(&description)
                .ok_or_else(|| WorthweaveError::Csv("invalid Robinhood split ratio".into()))?;
            balance = balance
                .checked_mul(Decimal::from(numerator))
                .and_then(|quantity| quantity.checked_div(Decimal::from(denominator)))
                .ok_or_else(|| {
                    WorthweaveError::Csv(
                        "Robinhood split exceeds the supported quantity range".into(),
                    )
                })?
                .round_dp(8);
            previous_date = date;
            previous_side = side;
            continue;
        }
        if previous_date == date && previous_side != "split" && previous_side != side {
            return Err(WorthweaveError::Csv(
                "Robinhood reported a buy and a sell for the same ticker and date without execution times".into(),
            ));
        }
        let coefficient: String = row.get(3)?;
        let scale: u32 = row.get(4)?;
        let quantity = coefficient
            .parse::<i128>()
            .ok()
            .and_then(|coefficient| Decimal::try_from_i128_with_scale(coefficient, scale).ok())
            .ok_or_else(|| WorthweaveError::Csv("invalid Robinhood share quantity".into()))?;
        let option = holding.starts_with("robinhood:US:option:");
        let change = match side.as_str() {
            "buy" if balance >= Decimal::ZERO => quantity,
            "sell" if balance >= quantity => -quantity,
            "option_short_open" if balance <= Decimal::ZERO => -quantity,
            "option_short_close" | "option_assignment" if -balance >= quantity => quantity,
            "option_exercise" if balance >= quantity => -quantity,
            "option_expire" if balance.abs() >= quantity => {
                if balance < Decimal::ZERO { quantity } else { -quantity }
            }
            _ if option => return Err(WorthweaveError::Csv(
                "Robinhood option activity does not match an open position. Import the earlier opening trades first.".into(),
            )),
            _ => return Err(WorthweaveError::Csv(
                "A Robinhood sale exceeds the shares acquired in the imported history. Import the earlier purchases first.".into(),
            )),
        };
        balance = balance.checked_add(change).ok_or_else(|| {
            WorthweaveError::Csv("Robinhood share quantity exceeds the supported range".into())
        })?;
        previous_date = date;
        previous_side = side;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::import_file;
    use super::*;
    use crate::db;
    use crate::models::CreateAccountInput;
    use std::str::FromStr;

    const HEADER: &str = "Activity Date,Process Date,Settle Date,Instrument,Description,Trans Code,Quantity,Price,Amount\n";
    const BUY: &str = "1/3/2026,1/3/2026,1/5/2026,EXMP,\"Example Company\nCUSIP: 00000AA00\",Buy,1.25,$40.00,($50.00)\n";
    const SELL: &str = "1/6/2026,1/6/2026,1/7/2026,EXMP,Example Company,Sell,0.5S,$50.00,$25.00\n";

    fn account(connection: &Connection, jurisdiction: &str) -> String {
        db::create_account(
            connection,
            &CreateAccountInput {
                broker: "robinhood".into(),
                jurisdiction: jurisdiction.into(),
                account_type: "individual_brokerage".into(),
                display_name: format!("Robinhood {jurisdiction}"),
            },
        )
        .expect("account")
        .id
    }

    #[test]
    fn imports_fractional_trades_and_cash_and_deduplicates_overlaps() {
        let directory = tempfile::tempdir().expect("directory");
        let mut connection = db::open(&directory.path().join("portfolio.db")).expect("database");
        let account_id = account(&connection, "US");
        let path = directory.path().join("activity.csv");
        let cash = concat!(
            "1/2/2026,1/2/2026,1/2/2026,,ACH Deposit,ACH,,,\"$1,200.00\"\n",
            "1/7/2026,1/7/2026,1/7/2026,EXMP,Cash dividend,CDIV,,,$2.30\n",
            "1/8/2026,1/8/2026,1/8/2026,,Interest,INT,,,$0.20\n",
            "1/9/2026,1/9/2026,1/9/2026,,ACH Withdrawal,ACH,,,($5.00)\n",
            "1/10/2026,1/10/2026,1/10/2026,,Gold Subscription Fee,GOLD,,,($5.00)\n"
        );
        std::fs::write(&path, format!("\u{feff}{HEADER}{BUY}{BUY}{cash}\"The data provided is for informational purposes only.\"\n")).expect("first export");
        let first = import_file(&mut connection, &account_id, &path, "individual_brokerage")
            .expect("import");
        assert_eq!(first.events_added, 7);
        assert_eq!(first.coverage_start, "2026-01-02");

        std::fs::write(
            &path,
            format!("{HEADER}{SELL}{BUY}{BUY}{cash},,,,,,,,,\"Informational disclaimer only.\"\n"),
        )
        .expect("overlap");
        let second = import_file(&mut connection, &account_id, &path, "individual_brokerage")
            .expect("import");
        assert_eq!(second.events_added, 1);
        assert_eq!(
            import_file(&mut connection, &account_id, &path, "individual_brokerage")
                .expect("repeat")
                .events_added,
            0
        );

        let holdings = crate::projections::holdings(&connection).expect("holdings");
        assert_eq!(holdings.len(), 1);
        assert_eq!(holdings[0].quantity, "2");
        assert_eq!(holdings[0].cost_basis.as_deref(), Some("80"));
        assert_eq!(holdings[0].name.as_deref(), Some("Example Company"));
        let income = crate::projections::income(&connection).expect("income");
        assert_eq!(
            Decimal::from_str(&income[0].dividends).unwrap(),
            Decimal::new(230, 2)
        );
        assert_eq!(
            Decimal::from_str(&income[0].interest).unwrap(),
            Decimal::new(20, 2)
        );
        let quote_count: u32 = connection
            .query_row("SELECT COUNT(*) FROM market_prices", [], |row| row.get(0))
            .expect("quotes");
        assert_eq!(quote_count, 0);
    }

    #[test]
    fn stock_split_keeps_basis_and_adjusts_realised_return() {
        let directory = tempfile::tempdir().unwrap();
        let mut db = db::open(&directory.path().join("portfolio.db")).unwrap();
        let account = account(&db, "US");
        db::update_settings(
            &db,
            &crate::models::UpdateSettingsInput {
                reporting_currency: "USD".into(),
            },
        )
        .unwrap();
        let path = directory.path().join("activity.csv");
        let split = "1/5/2026,1/5/2026,1/5/2026,EXMP,Stock split 2 for 1,SPL,,,\n";
        std::fs::write(&path, format!("{HEADER}{SELL}{split}{BUY}")).unwrap();
        import_file(&mut db, &account, &path, "individual_brokerage").unwrap();
        let holdings = crate::projections::holdings(&db).unwrap();
        assert_eq!(holdings[0].quantity, "2");
        assert_eq!(holdings[0].cost_basis.as_deref(), Some("40"));
        assert_eq!(
            crate::market::total_return_attribution(&db)
                .unwrap()
                .realized_gain_loss
                .as_deref(),
            Some("15")
        );
    }

    #[test]
    fn imports_short_and_long_options_with_expiry_and_physical_settlements() {
        let directory = tempfile::tempdir().unwrap();
        let mut db = db::open(&directory.path().join("portfolio.db")).unwrap();
        let account = account(&db, "US");
        db::update_settings(
            &db,
            &crate::models::UpdateSettingsInput {
                reporting_currency: "USD".into(),
            },
        )
        .unwrap();
        let path = directory.path().join("activity.csv");
        let openings = concat!(
            "1/3/2026,,,EXMP,EXMP 1/15/2026 Call $40,BTO,1,$2,($200)\n",
            "1/3/2026,,,SAMP,SAMP 1/15/2026 Put $30,STO,1,$1.50,$150\n",
            "1/3/2026,,,EXMP,EXMP 1/15/2026 Put $20,STO,2,$1,$200\n",
            "1/3/2026,,,SAMP,SAMP 1/15/2026 Put $15,BTO,1,$0.50,($50)\n",
        );
        std::fs::write(&path, format!("{HEADER}{openings}")).unwrap();
        import_file(&mut db, &account, &path, "individual_brokerage").unwrap();
        assert!(
            crate::projections::holdings(&db)
                .unwrap()
                .iter()
                .any(|holding| {
                    holding.quantity == "-2" && holding.cost_basis.as_deref() == Some("-200")
                })
        );

        let closures = concat!(
            "1/10/2026,,,EXMP,Option Exercise for EXMP 1/15/2026 Call $40,OEXCS,1,,\n",
            "1/10/2026,,,EXMP,Example Company Option Exercised,Buy,100,$40,\"($4,000)\"\n",
            "1/12/2026,,,SAMP,Option Assignment for SAMP 1/15/2026 Put $30,OASGN,1S,,\n",
            "1/12/2026,,,SAMP,Sample Company Option Assigned,Buy,100,$30,\"($3,000)\"\n",
            "1/13/2026,,,EXMP,EXMP 1/15/2026 Put $20,BTC,1S,$0.30,($30)\n",
            "1/15/2026,,,EXMP,Option Expiration for EXMP 1/15/2026 Put $20,OEXP,1S,,\n",
            "1/15/2026,,,SAMP,Option Expiration for SAMP 1/15/2026 Put $15,OEXP,1,,\n",
        );
        std::fs::write(&path, format!("{HEADER}{closures}")).unwrap();
        let result = import_file(&mut db, &account, &path, "individual_brokerage").unwrap();
        assert_eq!(result.events_added, 7);
        let holdings = crate::projections::holdings(&db).unwrap();
        assert_eq!(holdings.len(), 2);
        assert_eq!(holdings[0].cost_basis.as_deref(), Some("4200"));
        assert_eq!(holdings[1].cost_basis.as_deref(), Some("2850"));
        assert_eq!(
            crate::market::total_return_attribution(&db)
                .unwrap()
                .realized_gain_loss
                .as_deref(),
            Some("120")
        );
        let activity = crate::projections::activity(&db, 40).unwrap();
        let outflow = activity
            .iter()
            .find(|event| event.description == "Example Company Option Exercised")
            .unwrap();
        assert_eq!(outflow.amount.as_deref(), Some("-4000.00"));
        assert_eq!(
            import_file(&mut db, &account, &path, "individual_brokerage")
                .unwrap()
                .events_added,
            0
        );
    }

    #[test]
    fn rejects_unsupported_or_ambiguous_reports_without_committing_rows() {
        let directory = tempfile::tempdir().expect("directory");
        let mut connection = db::open(&directory.path().join("portfolio.db")).expect("database");
        let us = account(&connection, "US");
        let gb = account(&connection, "GB");
        let path = directory.path().join("activity.csv");
        let split = "1/5/2026,1/5/2026,1/5/2026,EXMP,Stock split,SPL,2,,\n";
        let ambiguous = SELL.replace("1/6/2026", "1/3/2026");
        for invalid in [
            format!("{HEADER}{BUY}{split}"),
            format!("{HEADER}{SELL}"),
            format!("{HEADER}{BUY}{ambiguous}"),
            format!("{HEADER}{}", BUY.replace("($50.00)", "$50.00")),
        ] {
            std::fs::write(&path, invalid).expect("invalid report");
            assert!(matches!(
                import_file(&mut connection, &us, &path, "individual_brokerage"),
                Err(WorthweaveError::Csv(_))
            ));
        }

        std::fs::write(&path, format!("{HEADER}{BUY}")).expect("buy");
        assert!(matches!(
            import_file(&mut connection, &gb, &path, "individual_brokerage"),
            Err(WorthweaveError::UnsupportedFile)
        ));
        let batches: u32 = connection
            .query_row("SELECT COUNT(*) FROM import_batches", [], |row| row.get(0))
            .expect("batches");
        assert_eq!(batches, 0);
        import_file(&mut connection, &us, &path, "individual_brokerage").expect("buy");

        std::fs::write(&path, format!("{HEADER}{ambiguous}")).expect("same-day sale");
        assert!(matches!(
            import_file(&mut connection, &us, &path, "individual_brokerage"),
            Err(WorthweaveError::Csv(_))
        ));
        let holdings = crate::projections::holdings(&connection).expect("holdings");
        assert_eq!(holdings[0].quantity, "1.25");
    }
}
