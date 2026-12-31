# Station readings

The collector accepts temperature readings over HTTPS. Each reading belongs to a station and has a UTC timestamp.

## Configuration

| Setting | Purpose |
| --- | --- |
| DB_DRIVER | Storage engine |
| AUDIT_DAYS | Retention period in days |

## Operations

Start the collector after the schema migration. Check the latest timestamp for each station before resuming ingestion.
