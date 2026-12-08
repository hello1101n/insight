-- insight_v3_rw: the insight-v3-core dataset store. A declare creates its
-- table and a delete drops it, on the request path.

CREATE ROLE IF NOT EXISTS insight_v3_rw;

GRANT SELECT, INSERT, CREATE TABLE, DROP TABLE ON insight_datasets.* TO insight_v3_rw;
