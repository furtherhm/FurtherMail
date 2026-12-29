// Release gate: verify the actual bundle with the key embedded in FurtherMail.
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};

fn main() -> Result<()> {
    let path = std::env::args().nth(1).context("missing updater bundle")?;
    let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))?;
    let public = config["plugins"]["updater"]["pubkey"].as_str().unwrap();
    let key = PublicKey::decode(&String::from_utf8(STANDARD.decode(public)?)?)?;
    let text = std::fs::read_to_string(format!("{path}.sig"))?;
    let signature = Signature::decode(&String::from_utf8(STANDARD.decode(text.trim())?)?)?;
    let bytes = std::fs::read(path)?;
    key.verify(&bytes, &signature, true)?;
    let version = concat!("version:", env!("CARGO_PKG_VERSION"));
    ensure!(
        signature
            .trusted_comment()
            .split('\t')
            .any(|field| field == version),
        "version mismatch"
    );
    println!("Verified {version}");
    Ok(())
}
