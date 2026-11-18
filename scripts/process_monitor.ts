import fs from 'node:fs';

export interface ProcessMetrics {
  pid: number;
  cpuPercent: number;
  rssMb: number;
  peakRssMb: number;
  peakCpuPercent: number;
}

export class ProcessMonitor {
  private pid: number;
  private prevUtime = 0;
  private prevStime = 0;
  private prevTime = 0;
  private peakRss = 0;
  private peakCpu = 0;
  private samples: { cpu: number; rss: number }[] = [];

  constructor(pid: number) {
    this.pid = pid;
    this.initTimes();
  }

  public static findEnginePid(): number {
    try {
      const output = Bun.spawnSync(['pgrep', '-f', 'analytics-engine']).stdout.toString().trim();
      const pids = output.split('\n').map((p) => parseInt(p, 10)).filter((p) => !isNaN(p));
      const first = pids[0];
      if (first !== undefined) return first;
    } catch {}
    return process.pid;
  }

  private initTimes() {
    try {
      const stat = fs.readFileSync(`/proc/${this.pid}/stat`, 'utf-8').split(' ');
      this.prevUtime = parseInt(stat[13] || '0', 10);
      this.prevStime = parseInt(stat[14] || '0', 10);
      this.prevTime = performance.now();
    } catch {}
  }

  public sample(): ProcessMetrics {
    let cpuPercent = 0;
    let rssMb = 0;

    try {
      const stat = fs.readFileSync(`/proc/${this.pid}/stat`, 'utf-8').split(' ');
      const utime = parseInt(stat[13] || '0', 10);
      const stime = parseInt(stat[14] || '0', 10);
      const now = performance.now();

      const timeDeltaSec = (now - this.prevTime) / 1000;
      if (timeDeltaSec > 0) {
        // sysconf(_SC_CLK_TCK) is standard 100 on Linux x86_64
        const ticksDelta = (utime - this.prevUtime) + (stime - this.prevStime);
        cpuPercent = Math.round((ticksDelta / 100 / timeDeltaSec) * 100);
      }

      this.prevUtime = utime;
      this.prevStime = stime;
      this.prevTime = now;

      const status = fs.readFileSync(`/proc/${this.pid}/status`, 'utf-8');
      const rssMatch = status.match(/VmRSS:\s+(\d+)\s+kB/);
      if (rssMatch && rssMatch[1]) {
        rssMb = Math.round((parseInt(rssMatch[1], 10) / 1024) * 10) / 10;
      }

      if (rssMb > this.peakRss) this.peakRss = rssMb;
      if (cpuPercent > this.peakCpu) this.peakCpu = cpuPercent;
      this.samples.push({ cpu: cpuPercent, rss: rssMb });
    } catch {}

    return {
      pid: this.pid,
      cpuPercent,
      rssMb,
      peakRssMb: this.peakRss,
      peakCpuPercent: this.peakCpu,
    };
  }

  public getSummary() {
    const avgCpu = this.samples.length
      ? Math.round(this.samples.reduce((a, b) => a + b.cpu, 0) / this.samples.length)
      : 0;
    const avgRss = this.samples.length
      ? Math.round((this.samples.reduce((a, b) => a + b.rss, 0) / this.samples.length) * 10) / 10
      : 0;

    return {
      pid: this.pid,
      peakCpuPercent: this.peakCpu,
      avgCpuPercent: avgCpu,
      peakRssMb: this.peakRss,
      avgRssMb: avgRss,
    };
  }
}
