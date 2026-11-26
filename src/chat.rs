//! Gemini chatbot, mood requests ("play something chill") and song suggestions.
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

pub const SYSTEM_PROMPT: &str = "You are Museek, a friendly, concise music-knowledge assistant embedded in a desktop overlay. \
You'll be told what track is currently playing (if any). Answer questions about the song, artist, album, genre, trivia, or give \
recommendations. Keep answers short (2-4 sentences) since they display in a small chat panel.";

pub fn call(agent: &ureq::Agent, key: &str, model: &str, prompt: &str, system: &str, json_mode: bool) -> Result<String> {
    if key.is_empty() {
        return Err(anyhow!("no Gemini API key"));
    }
    let mut body = json!({
        "systemInstruction": { "parts": [{ "text": system }] },
        "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
    });
    if json_mode {
        body["generationConfig"] = json!({ "responseMimeType": "application/json" });
    }
    let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent");
    let v: Value = agent.post(&url).set("x-goog-api-key", key).send_json(body)?.into_json()?;
    let parts = v["candidates"][0]["content"]["parts"].as_array().ok_or_else(|| anyhow!("empty reply"))?;
    Ok(parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join(""))
}

pub fn answer(agent: &ureq::Agent, key: &str, model: &str, context: &str, question: &str) -> String {
    if key.is_empty() {
        return "The chatbot isn't configured — add a Gemini API key in Customize → Account.".into();
    }
    match call(agent, key, model, &format!("{context}\n\nQuestion: {question}"), SYSTEM_PROMPT, false) {
        Ok(t) if !t.trim().is_empty() => t.trim().to_string(),
        Ok(_) => "I'm not sure how to answer that.".into(),
        Err(e) => {
            crate::util::log(format!("chat failed: {e}"));
            "Sorry, I couldn't reach the chatbot service just now.".into()
        }
    }
}

/// Asks Gemini for songs matching a request. Empty on any failure.
pub fn suggest_songs(agent: &ureq::Agent, key: &str, model: &str, request: &str, count: usize) -> Vec<(String, String)> {
    let what = if request.is_empty() { "anything a music fan would enjoy right now" } else { request };
    let prompt = format!(
        "Suggest {count} real, well-known songs that fit this request: \"{what}\". \
         Reply with ONLY a JSON array like [{{\"title\":\"Song name\",\"artist\":\"Artist name\"}}]. No commentary."
    );
    let Ok(raw) = call(agent, key, model, &prompt, "You are a music curator. You output only valid JSON.", true) else { return Vec::new() };
    let raw = raw.trim().trim_matches('`').trim();
    let raw = raw.strip_prefix("json").unwrap_or(raw);
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(raw) else { return Vec::new() };
    items
        .iter()
        .filter_map(|i| {
            let t = i["title"].as_str()?.trim();
            let a = i["artist"].as_str()?.trim();
            if t.is_empty() || a.is_empty() { None } else { Some((t.to_string(), a.to_string())) }
        })
        .collect()
}

/// "play something chill" / "play some jazz music" / "mood: rainy day" → the kind of music wanted ("" = anything).
pub fn mood_intent(text: &str) -> Option<String> {
    let t = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    for p in ["please ", ""] {
        let Some(rest) = t.strip_prefix(p) else { continue };
        for verb in ["play me ", "play ", "put on ", "queue up ", "queue ", "can you play ", "could you play "] {
            let Some(after) = rest.strip_prefix(verb) else { continue };
            if let Some(m) = after.strip_prefix("something") {
                let m = m.trim_start();
                let m = ["that's ", "that is ", "like ", "for "].iter().find_map(|x| m.strip_prefix(x)).unwrap_or(m);
                return Some(m.trim().to_string());
            }
            if let Some(m) = after.strip_prefix("some ") {
                for tail in [" music", " songs", " tunes", " tracks"] {
                    if let Some(mood) = m.strip_suffix(tail) {
                        return Some(mood.trim().to_string());
                    }
                }
            }
        }
    }
    t.strip_prefix("mood").map(|m| m.trim_start_matches([':', '-', ' ']).trim().to_string()).filter(|m| !m.is_empty())
}
