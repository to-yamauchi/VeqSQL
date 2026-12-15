//! Bounded, TLS-verified retrieval of the Cabinet Office holiday feed.
use std::{path::Path,time::{Duration,SystemTime,UNIX_EPOCH}};

const JAPAN_CSV:&str="https://www8.cao.go.jp/chosei/shukujitsu/syukujitsu.csv";
const MAX_BYTES:usize=1_000_000;
const COUNTRIES:&str=" AD AL AT BE BG BR BY CH CZ DE EE ES FR HR HU IE IT LI LT LU LV MC MD MT MX NL PL PT RO RS SE SI SK SM VA ZA ";

pub fn supported(country:&str)->bool { country=="JP" || (country.len()==2 && country.bytes().all(|b|b.is_ascii_uppercase()) && COUNTRIES.contains(&format!(" {country} "))) }

async fn download(url:&str)->Result<Vec<u8>,String> {
    let client=reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(20)).build().map_err(|_|"Cannot initialize holiday download")?;
    let mut response=client.get(url).send().await.map_err(|_|"Cannot download holidays")?.error_for_status().map_err(|_|"Cannot download holidays")?;
    if response.content_length().is_some_and(|n|n>MAX_BYTES as u64) {return Err("Holiday download is too large".into());}
    let mut bytes=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|"Cannot download holidays")? {
        if bytes.len().checked_add(chunk.len()).is_none_or(|n|n>MAX_BYTES) {return Err("Holiday download is too large".into());}
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub async fn run_auto(handle:tauri::AppHandle) {
    use tauri::Manager;
    loop {
        let path=super::business_calendar_path(&handle.state::<super::AppState>()).await;
        if let Ok(path)=path {
            let default=safesql_core::business_calendar::system_country().unwrap_or("");
            let _=safesql_core::business_calendar::select_country(&path,default,true).await;
            if let Ok(snapshot)=safesql_core::business_calendar::load(&path).await {
                let now=SystemTime::now().duration_since(UNIX_EPOCH).map(|x|x.as_secs()).unwrap_or(0);
                let updated=snapshot.updated_at.as_deref().and_then(|value|value.parse::<u64>().ok()).unwrap_or(0);
                let due=updated==0 || now<updated || now.saturating_sub(updated)>=86400;
                if due {
                    if let Some(country)=snapshot.selected_country.as_deref().filter(|country|supported(country)) {
                        let _=refresh(&path,country).await;
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(3600)).await;
    }
}

pub async fn refresh_japan(path:&Path)->Result<(),String> {
    let bytes=download(JAPAN_CSV).await?;
    let holidays=safesql_core::business_calendar::parse_japanese_holidays(&bytes)?;
    let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Invalid clock")?.as_secs().to_string();
    safesql_core::business_calendar::replace_holidays(path,"JP",&holidays,&now).await
}

pub async fn refresh(path:&Path,country:&str)->Result<(),String> {
    use chrono::Datelike;
    if !supported(country) {return Err("Unsupported holiday country".into());}
    if country=="JP" {return refresh_japan(path).await;}
    let year=chrono::Utc::now().year();
    let url=format!("https://openholidaysapi.org/PublicHolidays?countryIsoCode={country}&languageIsoCode=EN&validFrom={year}-01-01&validTo={}-12-31",year+1);
    let bytes=download(&url).await?;
    let holidays=parse_openholidays(&bytes,year)?;
    let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Invalid clock")?.as_secs().to_string();
    safesql_core::business_calendar::replace_holidays(path,country,&holidays,&now).await
}

fn parse_openholidays(bytes:&[u8],year:i32)->Result<Vec<safesql_core::business_calendar::Holiday>,String> {
    use chrono::{Datelike,NaiveDate};
    use std::collections::{BTreeMap,BTreeSet};
    let values:Vec<serde_json::Value>=serde_json::from_slice(bytes).map_err(|_|"Invalid holiday data")?;
    if values.len()>10_000 {return Err("Invalid holiday data".into());}
    let mut dates=BTreeMap::<NaiveDate,BTreeSet<String>>::new();
    for value in values {
        if value.get("nationwide").and_then(|v|v.as_bool())!=Some(true) {continue;}
        let start=NaiveDate::parse_from_str(value.get("startDate").and_then(|v|v.as_str()).ok_or("Invalid holiday date")?,"%Y-%m-%d").map_err(|_|"Invalid holiday date")?;
        let end=NaiveDate::parse_from_str(value.get("endDate").and_then(|v|v.as_str()).ok_or("Invalid holiday date")?,"%Y-%m-%d").map_err(|_|"Invalid holiday date")?;
        if start.year()<year || end.year()>year+1 || end<start || (end-start).num_days()>31 {return Err("Invalid holiday range".into());}
        let name=value.get("name").and_then(|v|v.as_array()).and_then(|v|v.first()).and_then(|v|v.get("text")).and_then(|v|v.as_str()).filter(|v|!v.trim().is_empty() && v.len()<=1024).ok_or("Invalid holiday name")?;
        let mut day=start;
        loop {dates.entry(day).or_default().insert(name.to_owned());if day==end {break;}day=day.succ_opt().ok_or("Invalid holiday date")?;}
    }
    if !(year..=year+1).all(|y|dates.keys().any(|d|d.year()==y)) {return Err("Incomplete holiday data".into());}
    Ok(dates.into_iter().map(|(date,names)|safesql_core::business_calendar::Holiday{date,name:names.into_iter().collect::<Vec<_>>().join(" / ")}).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn openholidays_rejects_partial_data_and_ignores_regional_holidays() {
        let row=|date:&str,nationwide:bool,name:&str|serde_json::json!({"startDate":date,"endDate":date,"nationwide":nationwide,"name":[{"text":name}]});
        let bytes=serde_json::to_vec(&vec![row("2026-01-01",true,"New year"),row("2026-01-01",true,"Another"),row("2026-02-02",false,"Regional"),row("2027-01-01",true,"New year")]).unwrap();
        let data=super::parse_openholidays(&bytes,2026).unwrap();
        assert_eq!(data.len(),2);assert_eq!(data[0].name,"Another / New year");
        let incomplete=serde_json::to_vec(&vec![row("2026-01-01",true,"New year")]).unwrap();
        assert!(super::parse_openholidays(&incomplete,2026).is_err());
        assert!(!super::supported("DE&x=1"));assert!(!super::supported("ZZ"));
    }
    #[test]
    #[ignore = "requires network access to OpenHolidays API"]
    fn german_feed_updates_isolated_calendar() {
        tauri::async_runtime::block_on(async {
            let dir=tempfile::tempdir().unwrap();let path=dir.path().join("calendar.db");
            safesql_core::business_calendar::select_country(&path,"DE",false).await.unwrap();
            super::refresh(&path,"DE").await.unwrap();
            let snapshot=safesql_core::business_calendar::load(&path).await.unwrap();
            assert_eq!(snapshot.country.as_deref(),Some("DE"));assert!(!snapshot.holidays.is_empty());
        });
    }
    #[test]
    #[ignore = "requires network access to the official source"]
    fn official_feed_updates_only_the_isolated_calendar() {
        tauri::async_runtime::block_on(async {
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("calendar.db");
        super::refresh_japan(&path).await.unwrap();
        let snapshot=safesql_core::business_calendar::load(&path).await.unwrap();
        assert_eq!(snapshot.country.as_deref(),Some("JP"));
        assert!(snapshot.holidays.iter().any(|h|h.date.to_string()=="2026-11-23"));
        });
    }
}
