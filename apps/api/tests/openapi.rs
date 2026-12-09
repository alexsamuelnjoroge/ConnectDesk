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

/// utoipa uses each handler's function name as its `operationId`; two
/// handlers named alike (`list`) silently merge in the generated client.
#[test]
fn operation_ids_are_unique() {
    let doc = ApiDoc::openapi();
    let mut seen = std::collections::HashMap::new();
    for (path, item) in &doc.paths.paths {
        let operations = [&item.get, &item.put, &item.post, &item.delete, &item.patch];
        for op in operations.into_iter().flatten() {
            let id = op.operation_id.clone().unwrap();
            if let Some(other) = seen.insert(id.clone(), path.clone()) {
                panic!("operationId {id:?} is used by both {other} and {path}");
            }
        }
    }
}
