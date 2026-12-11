CREATE TABLE IF NOT EXISTS keeper_status (
    id SMALLINT PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    authority TEXT NOT NULL,
    balance_lamports BIGINT NOT NULL,
    min_balance_lamports BIGINT NOT NULL,
    low_balance BOOLEAN NOT NULL,
    last_cycle_at TIMESTAMPTZ NOT NULL,
    tracked INTEGER NOT NULL,
    planned INTEGER NOT NULL,
    skipped_unchanged INTEGER NOT NULL,
    confirmed INTEGER NOT NULL,
    failed INTEGER NOT NULL,
    transactions INTEGER NOT NULL,
    priority_fee_micro_lamports BIGINT NOT NULL,
    last_error TEXT
);
ALTER TABLE registry_updates ADD COLUMN IF NOT EXISTS batch_size INTEGER;
CREATE INDEX IF NOT EXISTS registry_updates_mint_time ON registry_updates (mint, updated_at DESC);
