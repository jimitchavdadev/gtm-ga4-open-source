/**
 * Concurrency Probe: Identifies maximum sustainable concurrency & throughput peak
 */
const ENDPOINT = process.env.ENDPOINT || 'http://localhost:8080/api/v1/events/batch';
const BATCH_SIZE = parseInt(process.env.BATCH_SIZE || '2000', 10);
const CONCURRENCY_LEVELS = [10, 25, 50, 75, 100, 150, 200];
const BATCHES_PER_LEVEL = 10;

function generatePayload(batchSize: number, id: number) {
  const events = [];
  for (let i = 0; i < batchSize; i++) {
    events.push({
      name: i % 5 === 0 ? 'purchase' : 'page_view',
      params: { page_location: 'https://example.com/test', value: 29.99, batch_id: id },
    });
  }
  return JSON.stringify({ client_id: `probe_cid_${id}`, events });
}

async function testConcurrencyLevel(concurrency: number, batchSize: number) {
  const payload = generatePayload(batchSize, concurrency);
  let totalBatches = concurrency * BATCHES_PER_LEVEL;
  let completed = 0;
  let errors = 0;
  let latencies: number[] = [];

  const start = performance.now();

  const worker = async () => {
    for (let i = 0; i < BATCHES_PER_LEVEL; i++) {
      const t0 = performance.now();
      try {
        const res = await fetch(ENDPOINT, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: payload,
        });
        latencies.push(performance.now() - t0);
        if (res.ok) completed++;
        else errors++;
      } catch {
        errors++;
      }
    }
  };

  await Promise.all(Array.from({ length: concurrency }, () => worker()));
  const elapsedSec = (performance.now() - start) / 1000;
  const eventsIngested = completed * batchSize;
  const eventsPerSec = Math.round(eventsIngested / elapsedSec);
  const avgLat = (latencies.reduce((a, b) => a + b, 0) / latencies.length).toFixed(1);

  return { concurrency, eventsPerSec, avgLat, completed, errors, elapsedSec };
}

async function main() {
  console.log('='.repeat(75));
  console.log('⚡ CONCURRENCY SATURATION PROBE: FINDING MAXIMUM CONCURRENCY & PEAK RATE');
  console.log(`• Endpoint: ${ENDPOINT} | Batch Size: ${BATCH_SIZE.toLocaleString()} events/batch`);
  console.log('='.repeat(75));
  console.log(
    'Concurrency | Ingestion Rate   | Avg Latency | Completed Batches | Errors | Time'
  );
  console.log('-'.repeat(75));

  let peakRate = 0;
  let optimalConcurrency = 0;

  for (const c of CONCURRENCY_LEVELS) {
    const res = await testConcurrencyLevel(c, BATCH_SIZE);
    const rateStr = `${res.eventsPerSec.toLocaleString()} ev/s`.padEnd(16);
    const latStr = `${res.avgLat} ms`.padEnd(11);
    const timeStr = `${res.elapsedSec.toFixed(2)}s`;
    console.log(
      `  ${String(res.concurrency).padEnd(10)} | ${rateStr} | ${latStr} | ${String(res.completed).padEnd(17)} | ${String(res.errors).padEnd(6)} | ${timeStr}`
    );
    if (res.errors === 0 && res.eventsPerSec > peakRate) {
      peakRate = res.eventsPerSec;
      optimalConcurrency = res.concurrency;
    }
  }

  console.log('='.repeat(75));
  console.log(`🏆 Saturation Peak: ${peakRate.toLocaleString()} events/second at ${optimalConcurrency} concurrent workers`);
  console.log('='.repeat(75));
}

main().catch(console.error);
