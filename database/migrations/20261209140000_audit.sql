-- Audit log (ADR-0002 §5): who did what to which resource, written in the
-- same transaction as the change. Append-only.

CREATE TABLE audit_events (
    id            uuid PRIMARY KEY,  -- UUIDv7: sorts by time
    -- No ON DELETE action: deleting a workspace or user that has audit
    -- records fails until a retention policy decides what happens to them.
    tenant_id     uuid NOT NULL REFERENCES workspaces (id),
    actor_type    text NOT NULL CHECK (actor_type IN ('user', 'system')),
    actor_user_id uuid REFERENCES users (id),
    action        text NOT NULL CHECK (action ~ '^[a-z_]+\.[a-z_]+$'),
    resource_type text NOT NULL CHECK (resource_type ~ '^[a-z_]+$'),
    resource_id   uuid,
    metadata      jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(metadata) = 'object'),
    ip            inet,
    occurred_at   timestamptz NOT NULL DEFAULT now(),
    CHECK ((actor_type = 'user') = (actor_user_id IS NOT NULL))
);

-- Newest-first listing per workspace (keyset on id).
CREATE INDEX audit_events_tenant_id_id_idx ON audit_events (tenant_id, id DESC);
-- History of one resource.
CREATE INDEX audit_events_tenant_resource_idx
    ON audit_events (tenant_id, resource_type, resource_id);
CREATE INDEX audit_events_actor_user_id_idx ON audit_events (actor_user_id);

CREATE FUNCTION reject_audit_change() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'audit_events is append-only (% refused)', TG_OP
        USING ERRCODE = 'insufficient_privilege';
END;
$$;

CREATE TRIGGER audit_events_append_only
    BEFORE UPDATE OR DELETE ON audit_events
    FOR EACH ROW EXECUTE FUNCTION reject_audit_change();
CREATE TRIGGER audit_events_no_truncate
    BEFORE TRUNCATE ON audit_events
    FOR EACH STATEMENT EXECUTE FUNCTION reject_audit_change();
