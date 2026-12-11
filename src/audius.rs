//! Audius: a free, open music catalog (independent artists). No account or key needed. They ask apps to credit the artists
//! and send an app name — both done. https://docs.audius.org/developers/guides/rest-api
use crate::model::LocalTrack;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::io::Read;

const APP: &str = "Museek";
const HOSTS: [&str; 2] = ["https://api.audius.co", "https://discoveryprovider.audius.co"];

fn get(agent: &ureq::Agent, path: &str, query: &[(&str, &str)]) -> Result<Value> {
    let mut last = anyhow!("Audius isn't reachable right now");
    for host in HOSTS {
        let mut req = agent.get(&format!("{host}{path}")).query("app_name", APP);
        for (k, v) in query {
            req = req.query(k, v);
        }
        match req.call() {
            Ok(resp) => match resp.into_json::<Value>() {
                Ok(v) => return Ok(v),
                Err(e) => last = anyhow!("unexpected reply from Audius: {e}"),
            },
            Err(e) => last = anyhow!("{e}"),
        }
    }
    Err(last)
}

fn parse(v: &Value) -> Vec<LocalTrack> {
    v["data"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|t| t["is_streamable"].as_bool() != Some(false))
                .filter_map(|t| {
                    let id = t["id"].as_str()?.to_string();
                    let title = t["title"].as_str()?.to_string();
                    let art = t["artwork"]["480x480"].as_str().or_else(|| t["artwork"]["150x150"].as_str()).or_else(|| t["artwork"]["1000x1000"].as_str());
                    Some(LocalTrack {
                        id: format!("audius:{id}"),
                        title,
                        artist: t["user"]["name"].as_str().unwrap_or("Unknown artist").to_string(),
                        album: String::new(),
                        duration_ms: t["duration"].as_u64().unwrap_or(0) * 1000,
                        path: None,
                        stream_id: Some(id),
                        art_url: art.map(|s| s.to_string()),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn search(agent: &ureq::Agent, query: &str) -> Result<Vec<LocalTrack>> {
    Ok(parse(&get(agent, "/v1/tracks/search", &[("query", query), ("limit", "30")])?))
}

pub fn trending(agent: &ureq::Agent) -> Result<Vec<LocalTrack>> {
    Ok(parse(&get(agent, "/v1/tracks/trending", &[("limit", "30")])?))
}

/// Downloads the whole track (a few MB) so it can be played and sought freely. Use an agent without a short overall timeout.
pub fn download(agent: &ureq::Agent, id: &str) -> Result<Vec<u8>> {
    let mut last = anyhow!("Audius isn't reachable right now");
    for host in HOSTS {
        let url = format!("{host}/v1/tracks/{id}/stream");
        match agent.get(&url).query("app_name", APP).call() {
            Ok(resp) => {
                let mut bytes = Vec::new();
                resp.into_reader().take(90_000_000).read_to_end(&mut bytes)?;
                if bytes.len() < 10_000 {
                    last = anyhow!("Audius sent an empty file");
                    continue;
                }
                return Ok(bytes);
            }
            Err(e) => last = anyhow!("{e}"),
        }
    }
    if last.to_string().is_empty() {
        bail!("download failed");
    }
    Err(last)
}
