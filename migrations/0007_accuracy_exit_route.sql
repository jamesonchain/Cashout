-- How the estimate reached dollars: direct, two_hop or direct_and_two_hop.
ALTER TABLE accuracy_samples ADD COLUMN IF NOT EXISTS exit_route TEXT;
