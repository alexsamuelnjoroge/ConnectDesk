//! Guard (ADR-0002 §7): every table belongs to a workspace unless it is on
//! the short list of global tables. A new table without `tenant_id`, or
//! without an index for tenant-scoped queries, fails here.
#![allow(clippy::unwrap_used)]

use sqlx::PgPool;

/// Tables that are deliberately not tenant-owned (ADR-0001).
const GLOBAL_TABLES: [&str; 6] = [
    "_sqlx_migrations",
    "users",
    "workspaces",
    "sessions",
    "user_tokens",
    "login_failures",
];

async fn tables(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE'
         ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn the_global_table_list_is_current(pool: PgPool) {
    let tables = tables(&pool).await;
    for table in GLOBAL_TABLES {
        assert!(
            tables.iter().any(|t| t == table),
            "{table} no longer exists"
        );
    }
}

/// Every way a non-global table falls short of ADR-0002 §7.
async fn violations(pool: &PgPool) -> Vec<String> {
    let mut found = Vec::new();
    let tenant_owned: Vec<String> = tables(pool)
        .await
        .into_iter()
        .filter(|t| !GLOBAL_TABLES.contains(&t.as_str()))
        .collect();

    for table in &tenant_owned {
        let column: Option<(String, String)> = sqlx::query_as(
            "SELECT data_type::text, is_nullable::text FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1 AND column_name = 'tenant_id'",
        )
        .bind(table)
        .fetch_optional(pool)
        .await
        .unwrap();
        if column != Some(("uuid".into(), "NO".into())) {
            found.push(format!(
                "{table}: needs `tenant_id uuid NOT NULL`, or belongs in GLOBAL_TABLES \
                 (with an ADR saying why)"
            ));
            continue;
        }

        let references_workspaces: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM pg_constraint c
                 JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = ANY (c.conkey)
                 WHERE c.contype = 'f'
                   AND c.conrelid = ('public.' || quote_ident($1))::regclass
                   AND c.confrelid = 'public.workspaces'::regclass
                   AND a.attname = 'tenant_id'
                   AND cardinality(c.conkey) = 1)",
        )
        .bind(table)
        .fetch_one(pool)
        .await
        .unwrap();
        if !references_workspaces {
            found.push(format!("{table}: tenant_id must reference workspaces (id)"));
        }

        let indexed: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM pg_index i
                 JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = i.indkey[0]
                 WHERE i.indrelid = ('public.' || quote_ident($1))::regclass
                   AND a.attname = 'tenant_id')",
        )
        .bind(table)
        .fetch_one(pool)
        .await
        .unwrap();
        if !indexed {
            found.push(format!(
                "{table}: add an index whose first column is tenant_id"
            ));
        }
    }
    found
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn every_other_table_is_tenant_owned(pool: PgPool) {
    let found = violations(&pool).await;
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn the_guard_catches_tables_that_skip_tenancy(pool: PgPool) {
    for ddl in [
        "CREATE TABLE no_tenant (id uuid PRIMARY KEY)",
        "CREATE TABLE no_fk (id uuid PRIMARY KEY, tenant_id uuid NOT NULL)",
        "CREATE TABLE no_index (id uuid PRIMARY KEY,
             tenant_id uuid NOT NULL REFERENCES workspaces (id))",
    ] {
        sqlx::query(ddl).execute(&pool).await.unwrap();
    }
    let found = violations(&pool).await.join("\n");
    assert!(found.contains("no_tenant: needs"), "{found}");
    assert!(found.contains("no_fk: tenant_id must reference"), "{found}");
    assert!(found.contains("no_fk: add an index"), "{found}");
    assert!(found.contains("no_index: add an index"), "{found}");
}
