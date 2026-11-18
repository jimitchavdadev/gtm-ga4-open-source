/**
 * Full-Throttle Smoke Test: 10 Million Events Ingestion & PostgreSQL Storage
 * Unlimited concurrency & batch size with real-time throughput metrics.
 */

const args = process.argv.slice(2);
function getArg(prefix: string, fallback: string): string {
  const match = args.find((a) => a.startsWith(prefix));
  return match ? match.split('=')[1] ?? fallback : fallback;
}

const TARGET_EVENTS = parseInt(process.env.TARGET_EVENTS || getArg('--events=', '10000000'), 10);
const BATCH_SIZE = parseInt(process.env.BATCH_SIZE || getArg('--batch=', '5000'), 10);
const CONCURRENCY = parseInt(process.env.CONCURRENCY || getArg('--concurrency=', '50'), 10);
const ENDPOINT = process.env.ENDPOINT || getArg('--endpoint=', 'http://localhost:8080/api/v1/events/batch');

const EVENT_NAMES = ['page_view', 'view_item', 'add_to_cart', 'purchase', 'scroll'];

function createTemplatePayload(batchSize: number, workerId: number): string {
  const events = [];
  for (let i = 0; i < batchSize; i++) {
    const evName = EVENT_NAMES[i % EVENT_NAMES.length];
    events.push({
      name: evName,
      params: {
        page_location: `https://example.com/item-${(i % 500) + 1}`,
        engagement_time_msec: (i % 60) * 100,
        value: evName === 'purchase' ? 79.99 : undefined,
        currency: evName === 'purchase' ? 'USD' : undefined,
        item_id: `prod_${(i % 1000) + 1}`,
      },
    });
  }
  return JSON.stringify({ client_id: `client_worker_${workerId}`, events });
}

async function runWorker(
  workerId: number,
  totalBatches: number,
  onBatchDone: (count: number, latencyMs: number) => void
) {
  const payload = createTemplatePayload(BATCH_SIZE, workerId);
  for (let i = 0; i < totalBatches; i++) {
    const t0 = performance.now();
    const res = await fetch(ENDPOINT, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: payload,
    });
    const latency = performance.now() - t0;
    if (!res.ok) {
      throw new Error(`Worker ${workerId} failed with HTTP ${res.status}: ${await res.text()}`);
    }
    onBatchDone(BATCH_SIZE, latency);
  }
}

async function main() {
  const totalBatches = Math.ceil(TARGET_EVENTS / BATCH_SIZE);
  const batchesPerWorker = Math.ceil(totalBatches / CONCURRENCY);
  const actualTargetEvents = batchesPerWorker * CONCURRENCY * BATCH_SIZE;

  console.log('='.repeat(75));
  console.log('🚀 FULL-THROTTLE BENCHMARK: 10 MILLION EVENTS TO POSTGRESQL');
  console.log('='.repeat(75));
  console.log(`• Target Events:        ${actualTargetEvents.toLocaleString()}`);
  console.log(`• Batch Size:           ${BATCH_SIZE.toLocaleString()} events / request`);
  console.log(`• Concurrent Workers:   ${CONCURRENCY}`);
  console.log(`• Total HTTP Requests:  ${(batchesPerWorker * CONCURRENCY).toLocaleString()}`);
  console.log(`• Target Endpoint:      ${ENDPOINT}`);
  console.log('='.repeat(75));

  let completedEvents = 0;
  let completedBatches = 0;
  let totalLatencyMs = 0;
  let lastReportTime = performance.now();
  let lastReportEvents = 0;

  const testStartTime = performance.now();

  const progressInterval = setInterval(() => {
    const now = performance.now();
    const windowSec = (now - lastReportTime) / 1000;
    const windowEvents = completedEvents - lastReportEvents;
    const currentRate = windowSec > 0 ? Math.round(windowEvents / windowSec) : 0;
    const overallElapsedSec = (now - testStartTime) / 1000;
    const overallRate = overallElapsedSec > 0 ? Math.round(completedEvents / overallElapsedSec) : 0;
    const percent = ((completedEvents / actualTargetEvents) * 100).toFixed(1);

    console.log(
      `[${overallElapsedSec.toFixed(1).padStart(5)}s] Progress: ` +
      `${completedEvents.toLocaleString().padStart(11)} / ${actualTargetEvents.toLocaleString()} ` +
      `(${percent.padStart(5)}%) | Rate: ${currentRate.toLocaleString().padStart(8)} ev/s ` +
      `| Avg: ${overallRate.toLocaleString().padStart(8)} ev/s`
    );

    lastReportTime = now;
    lastReportEvents = completedEvents;
  }, 3000);

  const workers = Array.from({ length: CONCURRENCY }, (_, id) =>
    runWorker(id, batchesPerWorker, (count, lat) => {
      completedEvents += count;
      completedBatches += 1;
      totalLatencyMs += lat;
    })
  );

  await Promise.all(workers);
  clearInterval(progressInterval);

  const totalTimeSec = (performance.now() - testStartTime) / 1000;
  const avgThroughput = Math.round(completedEvents / totalTimeSec);
  const avgBatchLatency = (totalLatencyMs / completedBatches).toFixed(1);
  const reqPerSec = (completedBatches / totalTimeSec).toFixed(1);

  console.log('\n' + '='.repeat(75));
  console.log('🏆 10 MILLION EVENTS SMOKE TEST COMPLETED');
  console.log('='.repeat(75));
  console.log(`• Ingested Events:     ${completedEvents.toLocaleString()}`);
  console.log(`• Wall-Clock Time:     ${totalTimeSec.toFixed(2)} seconds (${(totalTimeSec / 60).toFixed(2)} minutes)`);
  console.log(`• Sustained Rate:      ${avgThroughput.toLocaleString()} events/second`);
  console.log(`• HTTP Request Rate:   ${reqPerSec} requests/second`);
  console.log(`• Avg Batch Latency:   ${avgBatchLatency} ms per batch`);
  console.log('='.repeat(75));
}

main().catch((err) => {
  console.error('❌ Benchmark error:', err);
  process.exit(1);
});
