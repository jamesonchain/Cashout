-- Each sample records which model made the estimate, plus the previous model's estimate for the
-- same snapshot, so a model change is scored against the old one on identical quotes.
ALTER TABLE accuracy_samples ADD COLUMN IF NOT EXISTS model_version TEXT NOT NULL DEFAULT 'v1';
ALTER TABLE accuracy_samples ADD COLUMN IF NOT EXISTS baseline_exit_usd NUMERIC(38,18);
ALTER TABLE accuracy_samples ADD COLUMN IF NOT EXISTS baseline_error_bps INTEGER;
