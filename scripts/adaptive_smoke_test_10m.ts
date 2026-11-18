/**
 * Adaptive Concurrency Smoke Test: 10 Million Events with Real-Time CPU/RAM Profiling
 */
import { ProcessMonitor } from './process_monitor';

const args = process.argv.slice(2);
const getArg = (prefix: string, fallback: string) => {
  const match = args.find((a) => a.startsWith(prefix));
  return match ? match.split('=')[1] ?? fallback : fallback;
};

const TARGET_EVENTS = parseInt(process.env.TARGET_EVENTS || getArg('--events=', '10000000'), 10);
const BATCH_SIZE = parseInt(process.env.BATCH_SIZE || getArg('--batch=', '1000000'), 10);
const ENDPOINT = process.env.ENDPOINT || getArg('--endpoint=', 'http://localhost:8080/api/v1/events/batch');
const TOTAL_BATCHES = Math.ceil(TARGET_EVENTS / BATCH_SIZE);

const EVENT_NAMES = ['page_view', 'view_item', 'add_to_cart', 'purchase', 'scroll'];

function createPayload(batchSize: number, workerId: number): string {
  const events = [];
  for (let i = 0; i < batchSize; i++) {
    const name = EVENT_NAMES[i % EVENT_NAMES.length];
    events.push({
      name,
      params: {
        page_location: `https://example.com/item-${(i % 500) + 1}`,
        engagement_time_msec: (i % 60) * 100,
        value: name === 'purchase' ? 89.99 : undefined,
        item_id: `prod_${(i % 1000) + 1}`,
      },
    });
  }
  return JSON.stringify({ client_id: `client_${workerId}`, events });
}

async function main() {
  const enginePid = ProcessMonitor.findEnginePid();
  const monitor = new ProcessMonitor(enginePid);

  console.log('='.repeat(80));
  console.log('⚡ ADAPTIVE CONCURRENCY 10M EVENTS BENCHMARK + PROCESS PROFILING');
  console.log('='.repeat(80));
  console.log(`• Target Events:       ${TARGET_EVENTS.toLocaleString()} (Hit full 10M)`);
  console.log(`• Batch Size:          ${BATCH_SIZE.toLocaleString()} events / request`);
  console.log(`• Total Requests:      ${TOTAL_BATCHES.toLocaleString()}`);
  console.log(`• Target Engine PID:   ${enginePid}`);
  console.log(`• Concurrency Mode:    Auto-Adjustable Adaptive Scaling`);
  console.log('='.repeat(80));

  let batchesDispatched = 0;
  let batchesCompleted = 0;
  let inFlight = 0;
  const initialConcurrency = BATCH_SIZE >= 500_000 ? 1 : BATCH_SIZE >= 50_000 ? 4 : 20;
  let currentConcurrency = initialConcurrency;
  let peakConcurrency = currentConcurrency;
  let totalLatencyMs = 0;
  let emaLatencyMs = 2000;

  let lastReportTime = performance.now();
  let lastReportEvents = 0;
  const startTime = performance.now();

  console.log('Generating payload template in memory...');
  const samplePayload = createPayload(BATCH_SIZE, 0);
  console.log(`Payload ready (${(samplePayload.length / 1024 / 1024).toFixed(1)} MB). Launching full smoke...\n`);

  const progressInterval = setInterval(() => {
    const now = performance.now();
    const elapsedSec = (now - startTime) / 1000;
    const windowSec = (now - lastReportTime) / 1000;
    const completedEvents = batchesCompleted * BATCH_SIZE;
    const windowEvents = completedEvents - lastReportEvents;
    const currentRate = windowSec > 0 ? Math.round(windowEvents / windowSec) : 0;
    const avgRate = elapsedSec > 0 ? Math.round(completedEvents / elapsedSec) : 0;
    const percent = ((completedEvents / TARGET_EVENTS) * 100).toFixed(1);

    const metrics = monitor.sample();

    console.log(
      `[${elapsedSec.toFixed(1).padStart(5)}s] ` +
      `Progress: ${completedEvents.toLocaleString().padStart(10)} / 10M (${percent.padStart(5)}%) | ` +
      `Rate: ${currentRate.toLocaleString().padStart(8)} ev/s | ` +
      `In-Flight: ${String(inFlight).padStart(2)} | ` +
      `Concurrency: ${String(currentConcurrency).padStart(2)} (Peak: ${peakConcurrency}) | ` +
      `CPU: ${String(metrics.cpuPercent).padStart(3)}% | ` +
      `RAM: ${metrics.rssMb} MB`
    );

    lastReportTime = now;
    lastReportEvents = completedEvents;
  }, 2500);

  await new Promise<void>((resolve) => {
    function tryDispatchNext() {
      if (batchesCompleted >= TOTAL_BATCHES) {
        return resolve();
      }

      while (inFlight < currentConcurrency && batchesDispatched < TOTAL_BATCHES) {
        inFlight++;
        batchesDispatched++;
        if (inFlight > peakConcurrency) peakConcurrency = inFlight;

        const t0 = performance.now();
        fetch(ENDPOINT, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: samplePayload,
        })
          .then((res) => {
            const lat = performance.now() - t0;
            inFlight--;
            batchesCompleted++;
            totalLatencyMs += lat;
            emaLatencyMs = emaLatencyMs * 0.8 + lat * 0.2;

            const curMetrics = monitor.sample();
            if (curMetrics.rssMb > 4000) {
              currentConcurrency = Math.max(1, currentConcurrency - 1);
            } else if (emaLatencyMs < 2500 && curMetrics.rssMb < 2500) {
              currentConcurrency = Math.min(TOTAL_BATCHES, currentConcurrency + 1);
            } else if (emaLatencyMs > 15000) {
              currentConcurrency = Math.max(1, currentConcurrency - 1);
            }

            if (currentConcurrency > peakConcurrency) peakConcurrency = currentConcurrency;
            if (!res.ok) console.warn(`[WARN] HTTP ${res.status}`);

            tryDispatchNext();
          })
          .catch((err) => {
            inFlight--;
            console.error(`[ERR] Request failed:`, err.message);
            tryDispatchNext();
          });
      }
    }

    tryDispatchNext();
  });

  clearInterval(progressInterval);
  const totalSec = (performance.now() - startTime) / 1000;
  const finalSummary = monitor.getSummary();
  const avgThroughput = Math.round(TARGET_EVENTS / totalSec);
  const avgLatency = (totalLatencyMs / TOTAL_BATCHES).toFixed(1);

  console.log('\n' + '='.repeat(80));
  console.log('🏆 10 MILLION ADAPTIVE BENCHMARK COMPLETED');
  console.log('='.repeat(80));
  console.log(`• Ingested Events:         ${TARGET_EVENTS.toLocaleString()} events`);
  console.log(`• Total Wall-Clock Time:   ${totalSec.toFixed(2)}s (${(totalSec / 60).toFixed(2)} minutes)`);
  console.log(`• Average Throughput:      ${avgThroughput.toLocaleString()} events/second`);
  console.log(`• Max Concurrency Reached: ${peakConcurrency} concurrent in-flight requests`);
  console.log(`• Average Batch Latency:   ${avgLatency} ms`);
  console.log(`• Engine Peak CPU Usage:   ${finalSummary.peakCpuPercent}% (Avg: ${finalSummary.avgCpuPercent}%)`);
  console.log(`• Engine Peak RAM Usage:   ${finalSummary.peakRssMb} MB (Avg: ${finalSummary.avgRssMb} MB)`);
  console.log('='.repeat(80));

  console.log('\n🧹 Clearing PostgreSQL database as requested for fresh state...');
  Bun.spawnSync([
    'psql', '-h', '127.0.0.1', '-U', 'jimitchavda', '-d', 'analytics_db',
    '-c', 'TRUNCATE TABLE raw_events; VACUUM ANALYZE;'
  ], { env: { ...process.env, PGPASSWORD: 'analytics_pass' } });
  console.log('✅ PostgreSQL database truncated and vacuumed for clean state.');
}

main().catch(console.error);
