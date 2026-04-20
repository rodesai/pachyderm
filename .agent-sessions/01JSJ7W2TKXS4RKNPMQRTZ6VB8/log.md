# Log

## 2026-04-20T09:20:24Z

M2-5 complete: __CHECKPOINT__ sentinel row shape; last_ingest_sequence on every fan-out + sentinel; Writer::process_entry now takes sequence: u64; CollectorSource::new accepts Option<u64>; 295 tests (was 277 baseline)

## 2026-04-20T09:20:35Z

Picked __CHECKPOINT__ sentinel over MAX(Scan): O(1) GetItem vs O(sessions) Scan, and the task brief explicitly said Prefer this approach. One TransactWriteItems slot (of DDB's 100) reserved for the sentinel → MAX_FAN_OUT_PER_SESSION now 99 (was 100). Threading sequence via constructor (CollectorSource::new's Option<u64> param, already matches upstream Collector::new's signature) was cleaner than a separate initialize method — mocks don't need to implement an extra trait method and the production path already constructed through the one site that needs it.
