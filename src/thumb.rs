use std::time::Duration;

use image::DynamicImage;

/// YouTube's static thumbnail; no API key needed. hqdefault is 480x360 and always exists.
pub fn url_for(id: &str) -> String {
    format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")
}

/// Blocking download + decode. Called from a worker thread, never from the UI thread.
pub fn fetch(url: &str) -> anyhow::Result<DynamicImage> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()?;
    let bytes = client.get(url).send()?.error_for_status()?.bytes()?;
    Ok(image::load_from_memory(&bytes)?)
}
