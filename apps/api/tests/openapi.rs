#![allow(clippy::unwrap_used)]

use connectdesk_api::ApiDoc;
use utoipa::OpenApi;

/// The committed spec is the input for the generated TypeScript client, so
/// it must always match the code. Fails in CI when someone changes the API
/// without re-exporting.
#[test]
fn committed_openapi_json_is_up_to_date() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/api-client/openapi.json"
    );
    let committed = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let generated = ApiDoc::openapi().to_pretty_json().unwrap() + "\n";

    assert!(
        committed == generated,
        "packages/api-client/openapi.json is out of date. Regenerate it with:\n  \
         cargo run -p connectdesk-api --bin export-openapi\n  \
         pnpm --filter @connectdesk/api-client generate"
    );
}
