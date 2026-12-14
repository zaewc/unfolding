-- Ops snapshot windows (#456). `ops_metrics::job_stats` filters
-- `state IN ('queued', 'running') OR finished_at >= <cutoff>` and `ai_spend`
-- filters `COALESCE(settled_at, started_at) >= <cutoff>`; neither had an index,
-- so every snapshot scanned the whole table.

-- Recently finished jobs. A comparison on finished_at implies NOT NULL, so rows
-- that are still queued or running stay out of the index.
CREATE INDEX jobs_finished_at_idx ON jobs (finished_at) WHERE finished_at IS NOT NULL;

-- Live jobs. The OR in job_stats needs both arms indexed for a bitmap OR; the
-- single-state claim and lease indexes cannot serve `state IN (...)`.
CREATE INDEX jobs_live_idx ON jobs (state) WHERE state IN ('queued', 'running');

-- Expression must match the query text exactly for the planner to use it.
CREATE INDEX ai_usage_window_idx ON ai_usage ((COALESCE(settled_at, started_at)));
