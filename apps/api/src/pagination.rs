//! Cursor pagination (ADR-0002 §6): `?limit=` (default 25, max 100) and
//! `?cursor=` from the previous page's `meta.next_cursor`.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use connectdesk_application::AppError;
use connectdesk_domain::validation::FieldError;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

pub const DEFAULT_LIMIT: u32 = 25;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PageQuery {
    /// Page size, 1 to 100. Default 25.
    pub limit: Option<u32>,
    /// `meta.next_cursor` from the previous page. Omit for the first page.
    pub cursor: Option<String>,
}

impl PageQuery {
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(DEFAULT_LIMIT)
    }

    /// The row id the cursor points after, if any.
    pub fn after_id(&self) -> Result<Option<Uuid>, AppError> {
        let Some(cursor) = self.cursor.as_deref() else {
            return Ok(None);
        };
        URL_SAFE_NO_PAD
            .decode(cursor)
            .ok()
            .and_then(|bytes| Uuid::from_slice(&bytes).ok())
            .map(Some)
            .ok_or_else(|| {
                AppError::Validation(vec![FieldError::new("cursor", "is not a valid cursor")])
            })
    }
}

/// Opaque to clients; inside, the last row's id.
pub fn encode_cursor(id: Uuid) -> String {
    URL_SAFE_NO_PAD.encode(id.as_bytes())
}

/// A page of a list: `{ data: [...], meta: { next_cursor } }`.
#[derive(Debug, Serialize, ToSchema)]
pub struct Page<T> {
    pub data: Vec<T>,
    pub meta: PageMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PageMeta {
    /// Pass as `cursor` for the next page; `null` on the last page.
    pub next_cursor: Option<String>,
}

impl<T> Page<T> {
    pub fn new(data: Vec<T>, next: Option<Uuid>) -> Self {
        Self {
            data,
            meta: PageMeta {
                next_cursor: next.map(encode_cursor),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_round_trip_and_garbage_is_rejected() {
        let id = Uuid::now_v7();
        let q = |cursor: &str| PageQuery {
            limit: None,
            cursor: Some(cursor.to_owned()),
        };
        assert_eq!(q(&encode_cursor(id)).after_id().unwrap(), Some(id));
        assert!(q("not a cursor").after_id().is_err());
        assert!(q("AAAA").after_id().is_err());
        assert_eq!(
            PageQuery {
                limit: None,
                cursor: None
            }
            .limit(),
            25
        );
    }
}
