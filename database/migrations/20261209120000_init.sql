-- Shared database helpers used by later migrations. No business tables yet.
--
-- IDs: UUIDv7 generated in Rust (PostgreSQL 18 also provides uuidv7()).
-- Timestamps: timestamptz, stored in UTC.

-- Keeps an `updated_at timestamptz` column current. Attach per table with:
--   CREATE TRIGGER set_updated_at BEFORE UPDATE ON <table>
--     FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE FUNCTION set_updated_at() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    NEW.updated_at := now();
    RETURN NEW;
END;
$$;
