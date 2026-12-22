//! Sending an alert to a webhook.

use anyhow::{Context, Result};

use crate::check::AlertBody;

/// POST `body` to `webhook` as JSON.
///
/// # Errors
///
/// Returns an error when the request cannot be made or the webhook answers
/// with a non-success status.
pub fn send(webhook: &str, body: &AlertBody) -> Result<u16> {
    let payload = serde_json::to_string(body)?;
    let response = ureq::post(webhook)
        .set("content-type", "application/json")
        .timeout(std::time::Duration::from_secs(10))
        .send_string(&payload)
        .map_err(|err| anyhow::anyhow!("posting to {webhook}: {err}"))?;
    let status = response.status();
    if !(200..300).contains(&status) {
        anyhow::bail!("{webhook} answered {status}");
    }
    Ok(status)
}

/// Check that a webhook URL is one we are willing to post to.
///
/// # Errors
///
/// Returns an error for anything that is not an `http` or `https` URL.
pub fn validate_webhook(url: &str) -> Result<()> {
    if url.starts_with("http://") || url.starts_with("https://") {
        Ok(())
    } else {
        Err(anyhow::anyhow!("{url} is not an http(s) webhook"))
    }
}

/// Send one alert and report what happened, without failing the caller.
pub fn send_and_log(webhook: &str, body: &AlertBody) {
    match send(webhook, body) {
        Ok(status) => println!("alert for {} delivered ({status})", body.id),
        Err(err) => eprintln!("alert for {} failed: {err:#}", body.id),
    }
}

/// The alert as pretty JSON, for tests and for `--print-alert`.
///
/// # Errors
///
/// Returns an error when the value cannot be serialized.
pub fn body_json(body: &AlertBody) -> Result<String> {
    serde_json::to_string_pretty(body).context("serializing the alert")
}
