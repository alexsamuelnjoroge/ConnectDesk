//! Writes the OpenAPI document generated from the API code.
//!
//! Usage, from the repository root:
//!   cargo run -p connectdesk-api --bin export-openapi [-- <output path>]
//!
//! The default output feeds the TypeScript client in packages/api-client.

use std::path::PathBuf;

use anyhow::Context;
use connectdesk_api::ApiDoc;
use utoipa::OpenApi;

const DEFAULT_OUTPUT: &str = "packages/api-client/openapi.json";

fn main() -> anyhow::Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_OUTPUT));

    let mut json = ApiDoc::openapi()
        .to_pretty_json()
        .context("failed to serialize the OpenAPI document")?;
    json.push('\n');

    std::fs::write(&output, json)
        .with_context(|| format!("failed to write {}", output.display()))?;
    eprintln!("wrote {}", output.display());
    Ok(())
}
