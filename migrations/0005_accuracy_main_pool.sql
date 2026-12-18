-- The pool that holds the most liquidity when the snapshot was taken, so error can be grouped
-- by the venue the estimate was built from, not only by Jupiter's route.
ALTER TABLE accuracy_samples ADD COLUMN IF NOT EXISTS main_pool_address TEXT;
ALTER TABLE accuracy_samples ADD COLUMN IF NOT EXISTS main_pool_dex TEXT;
